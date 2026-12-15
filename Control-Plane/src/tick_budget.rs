//! Zero-allocation, `Copy` deterministic 60Hz tick budget and phase-timing tracker.

/// Default server simulation tick rate in Hz.
pub const DEFAULT_TICK_RATE_HZ: u32 = 60;

/// Default per-tick budget at 60 Hz in nanoseconds (`ceil(1_000_000_000 / 60)`).
pub const DEFAULT_TICK_BUDGET_NS: u64 = 16_666_667;

/// Consecutive overrun ticks required to escalate from `Normal` to `TrimNonEssential`.
pub const TRIM_ENTER_STREAK: u32 = 3;

/// Consecutive overrun ticks required to escalate to `CriticalDegrade`.
pub const CRITICAL_ENTER_STREAK: u32 = 6;

/// Consecutive within-budget ticks required to step down one load-shedding level.
pub const RECOVERY_EXIT_STREAK: u32 = 5;

/// Computes the per-tick budget in nanoseconds for a given tick rate in Hz.
///
/// Returns [`DEFAULT_TICK_BUDGET_NS`] if `hz == 0`.
#[must_use]
pub const fn budget_ns_for_hz(hz: u32) -> u64 {
    if hz == 0 {
        DEFAULT_TICK_BUDGET_NS
    } else {
        1_000_000_000u64.div_ceil(hz as u64)
    }
}

/// Execution phases accounted within a single server tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TickPhase {
    Ingress,
    Simulation,
    Combat,
    Egress,
}

/// Adaptive load-shedding level driven by overrun streaks and recovery hysteresis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum LoadSheddingLevel {
    #[default]
    Normal,
    TrimNonEssential,
    CriticalDegrade,
}

/// Per-phase nanosecond durations for a single tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhaseTimingsNs {
    pub ingress: u64,
    pub simulation: u64,
    pub combat: u64,
    pub egress: u64,
}

impl PhaseTimingsNs {
    /// Returns the saturating sum of all four phase durations in nanoseconds.
    #[must_use]
    pub const fn total_ns(&self) -> u64 {
        self.ingress
            .saturating_add(self.simulation)
            .saturating_add(self.combat)
            .saturating_add(self.egress)
    }

    /// Accumulates `duration_ns` into `phase` using saturating arithmetic.
    pub fn add_phase(&mut self, phase: TickPhase, duration_ns: u64) {
        match phase {
            TickPhase::Ingress => self.ingress = self.ingress.saturating_add(duration_ns),
            TickPhase::Simulation => self.simulation = self.simulation.saturating_add(duration_ns),
            TickPhase::Combat => self.combat = self.combat.saturating_add(duration_ns),
            TickPhase::Egress => self.egress = self.egress.saturating_add(duration_ns),
        }
    }

    /// Returns the duration in nanoseconds recorded for `phase`.
    #[must_use]
    pub const fn get(&self, phase: TickPhase) -> u64 {
        match phase {
            TickPhase::Ingress => self.ingress,
            TickPhase::Simulation => self.simulation,
            TickPhase::Combat => self.combat,
            TickPhase::Egress => self.egress,
        }
    }

    /// Returns the phase with the highest duration, or `None` if all phases are zero.
    #[must_use]
    pub const fn dominant_phase(&self) -> Option<TickPhase> {
        let mut best = if self.ingress > 0 {
            Some(TickPhase::Ingress)
        } else {
            None
        };
        let mut best_val = self.ingress;

        if self.simulation > best_val {
            best_val = self.simulation;
            best = Some(TickPhase::Simulation);
        }
        if self.combat > best_val {
            best_val = self.combat;
            best = Some(TickPhase::Combat);
        }
        if self.egress > best_val {
            best = Some(TickPhase::Egress);
        }
        best
    }
}

/// Summary snapshot emitted at the end of each completed tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickReport {
    pub tick_index: u64,
    pub total_ns: u64,
    pub phases: PhaseTimingsNs,
    pub overrun: bool,
    pub overrun_ns: u64,
    pub headroom_ns: u64,
    pub ewma_ns: u64,
    pub peak_ns: u64,
    pub overrun_streak: u32,
    pub load_shedding: LoadSheddingLevel,
}

/// Zero-allocation, `Copy` deterministic 60Hz tick budget and phase-timing tracker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickBudgetTracker {
    budget_ns: u64,
    tick_count: u64,
    overrun_count: u64,
    overrun_streak: u32,
    max_overrun_streak: u32,
    recovery_streak: u32,
    ewma_ns: u64,
    peak_ns: u64,
    last_total_ns: u64,
    last_phases: PhaseTimingsNs,
    load_shedding: LoadSheddingLevel,
    backward_clock_events: u64,
    tick_active: bool,
    tick_start_ns: u64,
    phase_cursor_ns: u64,
    current_phases: PhaseTimingsNs,
}

impl Default for TickBudgetTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl TickBudgetTracker {
    /// Creates a tracker configured for the default 60Hz budget (`16_666_667` ns).
    #[must_use]
    pub const fn new() -> Self {
        Self::with_budget_ns(DEFAULT_TICK_BUDGET_NS)
    }

    /// Creates a tracker with a custom tick budget in nanoseconds (clamped to >= 1).
    #[must_use]
    pub const fn with_budget_ns(budget_ns: u64) -> Self {
        let clamped_budget = if budget_ns == 0 { 1 } else { budget_ns };
        Self {
            budget_ns: clamped_budget,
            tick_count: 0,
            overrun_count: 0,
            overrun_streak: 0,
            max_overrun_streak: 0,
            recovery_streak: 0,
            ewma_ns: 0,
            peak_ns: 0,
            last_total_ns: 0,
            last_phases: PhaseTimingsNs {
                ingress: 0,
                simulation: 0,
                combat: 0,
                egress: 0,
            },
            load_shedding: LoadSheddingLevel::Normal,
            backward_clock_events: 0,
            tick_active: false,
            tick_start_ns: 0,
            phase_cursor_ns: 0,
            current_phases: PhaseTimingsNs {
                ingress: 0,
                simulation: 0,
                combat: 0,
                egress: 0,
            },
        }
    }

    /// Creates a tracker configured for `hz` ticks per second.
    #[must_use]
    pub const fn with_hz(hz: u32) -> Self {
        Self::with_budget_ns(budget_ns_for_hz(hz))
    }

    /// Starts a new tick at monotonic timestamp `now_ns`.
    pub fn begin_tick(&mut self, now_ns: u64) {
        self.tick_active = true;
        self.tick_start_ns = now_ns;
        self.phase_cursor_ns = now_ns;
        self.current_phases = PhaseTimingsNs::default();
    }

    /// Records elapsed time for `phase` from the previous cursor up to `now_ns`.
    ///
    /// May be mixed with [`Self::record_phase_duration`] within an active tick; both advance the
    /// phase cursor so elapsed time is not double-counted. Clamps backward or zero timestamps
    /// safely to `0` ns without moving the cursor backward.
    pub fn record_phase_until(&mut self, phase: TickPhase, now_ns: u64) -> u64 {
        if !self.tick_active {
            return 0;
        }
        if now_ns < self.phase_cursor_ns {
            self.backward_clock_events = self.backward_clock_events.saturating_add(1);
            return 0;
        }
        let delta = now_ns - self.phase_cursor_ns;
        self.phase_cursor_ns = now_ns;
        self.current_phases.add_phase(phase, delta);
        delta
    }

    /// Directly accumulates an externally measured `duration_ns` into `phase`.
    ///
    /// When called during an active tick (between [`Self::begin_tick`] and [`Self::end_tick`]),
    /// this also advances the internal phase cursor by `duration_ns` (saturating) so mixing
    /// [`Self::record_phase_until`] and `record_phase_duration` within the same tick does not
    /// double-count elapsed time.
    pub fn record_phase_duration(&mut self, phase: TickPhase, duration_ns: u64) {
        self.current_phases.add_phase(phase, duration_ns);
        if self.tick_active {
            self.phase_cursor_ns = self.phase_cursor_ns.saturating_add(duration_ns);
        }
    }

    /// Completes the active tick at monotonic timestamp `now_ns` and updates tracker metrics.
    pub fn end_tick(&mut self, now_ns: u64) -> TickReport {
        let clock_total = if self.tick_active {
            if now_ns < self.phase_cursor_ns {
                self.backward_clock_events = self.backward_clock_events.saturating_add(1);
                0
            } else {
                now_ns.saturating_sub(self.tick_start_ns)
            }
        } else {
            0
        };
        self.tick_active = false;
        let phases = self.current_phases;
        self.current_phases = PhaseTimingsNs::default();
        let total_ns = clock_total.max(phases.total_ns());
        self.commit_tick(total_ns, phases)
    }

    /// Records a full tick directly from pre-measured phase durations.
    pub fn record_tick(&mut self, phases: PhaseTimingsNs) -> TickReport {
        self.tick_active = false;
        self.current_phases = PhaseTimingsNs::default();
        let total_ns = phases.total_ns();
        self.commit_tick(total_ns, phases)
    }

    /// Resets the recorded peak tick duration to `0`.
    pub fn reset_peak(&mut self) {
        self.peak_ns = 0;
    }

    #[must_use]
    pub const fn budget_ns(&self) -> u64 {
        self.budget_ns
    }

    #[must_use]
    pub const fn tick_count(&self) -> u64 {
        self.tick_count
    }

    #[must_use]
    pub const fn overrun_count(&self) -> u64 {
        self.overrun_count
    }

    #[must_use]
    pub const fn overrun_streak(&self) -> u32 {
        self.overrun_streak
    }

    #[must_use]
    pub const fn max_overrun_streak(&self) -> u32 {
        self.max_overrun_streak
    }

    #[must_use]
    pub const fn recovery_streak(&self) -> u32 {
        self.recovery_streak
    }

    #[must_use]
    pub const fn ewma_ns(&self) -> u64 {
        self.ewma_ns
    }

    #[must_use]
    pub const fn peak_ns(&self) -> u64 {
        self.peak_ns
    }

    #[must_use]
    pub const fn last_total_ns(&self) -> u64 {
        self.last_total_ns
    }

    #[must_use]
    pub const fn last_phases(&self) -> PhaseTimingsNs {
        self.last_phases
    }

    #[must_use]
    pub const fn load_shedding_level(&self) -> LoadSheddingLevel {
        self.load_shedding
    }

    #[must_use]
    pub const fn backward_clock_events(&self) -> u64 {
        self.backward_clock_events
    }

    fn commit_tick(&mut self, total_ns: u64, phases: PhaseTimingsNs) -> TickReport {
        let tick_index = self.tick_count;
        self.tick_count = self.tick_count.saturating_add(1);
        self.last_total_ns = total_ns;
        self.last_phases = phases;
        if total_ns > self.peak_ns {
            self.peak_ns = total_ns;
        }

        self.ewma_ns = if tick_index == 0 {
            total_ns
        } else {
            (((self.ewma_ns as u128) * 7 + (total_ns as u128)) / 8) as u64
        };

        let overrun = total_ns > self.budget_ns;
        let overrun_ns = total_ns.saturating_sub(self.budget_ns);
        let headroom_ns = self.budget_ns.saturating_sub(total_ns);

        if overrun {
            self.overrun_count = self.overrun_count.saturating_add(1);
            self.overrun_streak = self.overrun_streak.saturating_add(1);
            if self.overrun_streak > self.max_overrun_streak {
                self.max_overrun_streak = self.overrun_streak;
            }
            self.recovery_streak = 0;
        } else {
            self.overrun_streak = 0;
            self.recovery_streak = self.recovery_streak.saturating_add(1);
        }

        self.load_shedding = match self.load_shedding {
            LoadSheddingLevel::Normal => {
                if self.overrun_streak >= CRITICAL_ENTER_STREAK {
                    LoadSheddingLevel::CriticalDegrade
                } else if self.overrun_streak >= TRIM_ENTER_STREAK {
                    LoadSheddingLevel::TrimNonEssential
                } else {
                    LoadSheddingLevel::Normal
                }
            }
            LoadSheddingLevel::TrimNonEssential => {
                if self.overrun_streak >= CRITICAL_ENTER_STREAK {
                    LoadSheddingLevel::CriticalDegrade
                } else if self.recovery_streak >= RECOVERY_EXIT_STREAK {
                    self.recovery_streak = 0;
                    LoadSheddingLevel::Normal
                } else {
                    LoadSheddingLevel::TrimNonEssential
                }
            }
            LoadSheddingLevel::CriticalDegrade => {
                if self.recovery_streak >= RECOVERY_EXIT_STREAK {
                    self.recovery_streak = 0;
                    LoadSheddingLevel::TrimNonEssential
                } else {
                    LoadSheddingLevel::CriticalDegrade
                }
            }
        };

        TickReport {
            tick_index,
            total_ns,
            phases,
            overrun,
            overrun_ns,
            headroom_ns,
            ewma_ns: self.ewma_ns,
            peak_ns: self.peak_ns,
            overrun_streak: self.overrun_streak,
            load_shedding: self.load_shedding,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_copy<T: Copy>() {}

    #[test]
    fn tracker_is_copy_and_zero_alloc_sized() {
        assert_copy::<TickBudgetTracker>();
        assert_copy::<PhaseTimingsNs>();
        assert_copy::<TickReport>();
        assert_copy::<TickPhase>();
        assert_copy::<LoadSheddingLevel>();

        let mut t1 = TickBudgetTracker::new();
        assert_eq!(t1.budget_ns(), DEFAULT_TICK_BUDGET_NS);
        assert_eq!(budget_ns_for_hz(60), 16_666_667);
        assert_eq!(budget_ns_for_hz(0), DEFAULT_TICK_BUDGET_NS);
        assert_eq!(TickBudgetTracker::with_hz(30).budget_ns(), 33_333_334);

        let r1 = t1.record_tick(PhaseTimingsNs {
            ingress: 1_000_000,
            simulation: 2_000_000,
            combat: 3_000_000,
            egress: 1_000_000,
        });
        let t2 = t1;
        assert_eq!(t1, t2);
        assert_eq!(r1.total_ns, 7_000_000);
        assert_eq!(t2.tick_count(), 1);
    }

    #[test]
    fn phase_accounting_and_dominant_phase() {
        let mut tracker = TickBudgetTracker::new();
        assert_eq!(PhaseTimingsNs::default().dominant_phase(), None);

        tracker.begin_tick(1_000_000_000);
        let d_ing = tracker.record_phase_until(TickPhase::Ingress, 1_001_500_000);
        let d_sim = tracker.record_phase_until(TickPhase::Simulation, 1_006_500_000);
        let d_cbt = tracker.record_phase_until(TickPhase::Combat, 1_009_000_000);
        let d_egr = tracker.record_phase_until(TickPhase::Egress, 1_010_000_000);
        let report = tracker.end_tick(1_010_000_000);

        assert_eq!(d_ing, 1_500_000);
        assert_eq!(d_sim, 5_000_000);
        assert_eq!(d_cbt, 2_500_000);
        assert_eq!(d_egr, 1_000_000);
        assert_eq!(report.total_ns, 10_000_000);
        assert!(!report.overrun);
        assert_eq!(report.overrun_ns, 0);
        assert_eq!(report.headroom_ns, DEFAULT_TICK_BUDGET_NS - 10_000_000);
        assert_eq!(report.phases.dominant_phase(), Some(TickPhase::Simulation));
        assert_eq!(report.phases.get(TickPhase::Combat), 2_500_000);
        assert_eq!(tracker.last_total_ns(), 10_000_000);
        assert_eq!(tracker.last_phases(), report.phases);
    }

    #[test]
    fn direct_phase_durations_work_without_begin_tick() {
        let mut tracker = TickBudgetTracker::new();
        assert_eq!(tracker.record_phase_until(TickPhase::Ingress, 5_000), 0);

        tracker.record_phase_duration(TickPhase::Ingress, 1_000_000);
        tracker.record_phase_duration(TickPhase::Egress, 2_000_000);
        let report = tracker.end_tick(0);

        assert_eq!(report.total_ns, 3_000_000);
        assert_eq!(report.phases.dominant_phase(), Some(TickPhase::Egress));
    }

    #[test]
    fn mixed_phase_until_and_duration_does_not_double_count() {
        let mut tracker = TickBudgetTracker::with_budget_ns(45);
        tracker.begin_tick(0);

        assert_eq!(tracker.record_phase_until(TickPhase::Ingress, 10), 10);
        tracker.record_phase_duration(TickPhase::Simulation, 20);
        assert_eq!(tracker.record_phase_until(TickPhase::Egress, 40), 10);
        let report = tracker.end_tick(40);

        assert_eq!(report.phases.ingress, 10);
        assert_eq!(report.phases.simulation, 20);
        assert_eq!(report.phases.egress, 10);
        assert_eq!(report.total_ns, 40);
        assert!(!report.overrun);
    }

    #[test]
    fn within_budget_vs_overrun_streaks_and_peak_tracking() {
        let mut tracker = TickBudgetTracker::with_budget_ns(16_666_667);

        let r1 = tracker.record_tick(PhaseTimingsNs {
            ingress: 5_000_000,
            ..Default::default()
        });
        assert!(!r1.overrun);
        assert_eq!(r1.overrun_streak, 0);
        assert_eq!(tracker.overrun_count(), 0);
        assert_eq!(tracker.peak_ns(), 5_000_000);
        assert_eq!(tracker.recovery_streak(), 1);

        let r2 = tracker.record_tick(PhaseTimingsNs {
            simulation: 20_000_000,
            ..Default::default()
        });
        assert!(r2.overrun);
        assert_eq!(r2.overrun_ns, 20_000_000 - 16_666_667);
        assert_eq!(r2.headroom_ns, 0);
        assert_eq!(r2.overrun_streak, 1);
        assert_eq!(tracker.overrun_count(), 1);
        assert_eq!(tracker.peak_ns(), 20_000_000);
        assert_eq!(tracker.recovery_streak(), 0);

        let r3 = tracker.record_tick(PhaseTimingsNs {
            combat: 18_000_000,
            ..Default::default()
        });
        assert!(r3.overrun);
        assert_eq!(r3.overrun_streak, 2);
        assert_eq!(tracker.max_overrun_streak(), 2);
        assert_eq!(tracker.peak_ns(), 20_000_000);

        let r4 = tracker.record_tick(PhaseTimingsNs {
            egress: 4_000_000,
            ..Default::default()
        });
        assert!(!r4.overrun);
        assert_eq!(r4.overrun_streak, 0);
        assert_eq!(tracker.max_overrun_streak(), 2);
        assert_eq!(tracker.peak_ns(), 20_000_000);

        tracker.reset_peak();
        assert_eq!(tracker.peak_ns(), 0);
    }

    #[test]
    fn ewma_converges_deterministically_without_overflow() {
        let mut tracker = TickBudgetTracker::new();
        let r0 = tracker.record_tick(PhaseTimingsNs {
            simulation: 10_000_000,
            ..Default::default()
        });
        assert_eq!(r0.ewma_ns, 10_000_000);
        assert_eq!(tracker.ewma_ns(), 10_000_000);

        let mut prev = r0.ewma_ns;
        for _ in 0..40 {
            let r = tracker.record_tick(PhaseTimingsNs {
                simulation: 20_000_000,
                ..Default::default()
            });
            assert!(r.ewma_ns >= prev);
            assert!(r.ewma_ns <= 20_000_000);
            prev = r.ewma_ns;
        }
        assert!(
            prev > 19_900_000,
            "expected EWMA to converge near 20_000_000, got {prev}"
        );

        let mut max_tracker = TickBudgetTracker::with_budget_ns(0);
        assert_eq!(max_tracker.budget_ns(), 1);
        let r_max = max_tracker.record_tick(PhaseTimingsNs {
            ingress: u64::MAX,
            simulation: u64::MAX,
            combat: 100,
            egress: 100,
        });
        assert_eq!(r_max.total_ns, u64::MAX);
        assert_eq!(r_max.ewma_ns, u64::MAX);
        let r_max2 = max_tracker.record_tick(PhaseTimingsNs {
            ingress: u64::MAX,
            ..Default::default()
        });
        assert_eq!(r_max2.ewma_ns, u64::MAX);
    }

    #[test]
    fn backward_and_zero_timestamps_are_clamped_safely() {
        let mut tracker = TickBudgetTracker::new();
        tracker.begin_tick(10_000_000);

        let d0 = tracker.record_phase_until(TickPhase::Ingress, 0);
        assert_eq!(d0, 0);
        assert_eq!(tracker.backward_clock_events(), 1);

        let d1 = tracker.record_phase_until(TickPhase::Simulation, 15_000_000);
        assert_eq!(d1, 5_000_000);

        let report = tracker.end_tick(12_000_000);
        assert_eq!(tracker.backward_clock_events(), 2);
        assert_eq!(report.total_ns, 5_000_000);
    }

    #[test]
    fn load_shedding_escalation_and_hysteresis_recovery() {
        let mut tracker = TickBudgetTracker::new();
        let over = PhaseTimingsNs {
            simulation: 18_000_000,
            ..Default::default()
        };
        let ok = PhaseTimingsNs {
            simulation: 8_000_000,
            ..Default::default()
        };

        tracker.record_tick(over);
        let r = tracker.record_tick(over);
        assert_eq!(r.load_shedding, LoadSheddingLevel::Normal);

        let r = tracker.record_tick(over);
        assert_eq!(r.load_shedding, LoadSheddingLevel::TrimNonEssential);

        for _ in 0..4 {
            let r = tracker.record_tick(ok);
            assert_eq!(r.load_shedding, LoadSheddingLevel::TrimNonEssential);
        }

        let r = tracker.record_tick(ok);
        assert_eq!(r.load_shedding, LoadSheddingLevel::Normal);

        for i in 0..6 {
            let r = tracker.record_tick(over);
            if i < 2 {
                assert_eq!(r.load_shedding, LoadSheddingLevel::Normal);
            } else if i < 5 {
                assert_eq!(r.load_shedding, LoadSheddingLevel::TrimNonEssential);
            } else {
                assert_eq!(r.load_shedding, LoadSheddingLevel::CriticalDegrade);
            }
        }

        for _ in 0..4 {
            assert_eq!(
                tracker.record_tick(ok).load_shedding,
                LoadSheddingLevel::CriticalDegrade
            );
        }
        assert_eq!(
            tracker.record_tick(ok).load_shedding,
            LoadSheddingLevel::TrimNonEssential
        );

        for _ in 0..4 {
            assert_eq!(
                tracker.record_tick(ok).load_shedding,
                LoadSheddingLevel::TrimNonEssential
            );
        }
        assert_eq!(
            tracker.record_tick(ok).load_shedding,
            LoadSheddingLevel::Normal
        );
        assert_eq!(tracker.load_shedding_level(), LoadSheddingLevel::Normal);
    }
}

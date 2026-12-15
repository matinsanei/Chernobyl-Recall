//! Authoritative, zero-allocation Battle Royale match lifecycle state machine.
//!
//! Lifecycle:
//! `WaitingForPlayers -> Countdown -> InFlight -> Active -> VictoryCelebration -> Resetting -> WaitingForPlayers`

/// Authoritative match lifecycle phase.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MatchPhase {
    WaitingForPlayers = 0,
    Countdown = 1,
    InFlight = 2,
    Active = 3,
    VictoryCelebration = 4,
    Resetting = 5,
}

impl MatchPhase {
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    #[must_use]
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::WaitingForPlayers),
            1 => Some(Self::Countdown),
            2 => Some(Self::InFlight),
            3 => Some(Self::Active),
            4 => Some(Self::VictoryCelebration),
            5 => Some(Self::Resetting),
            _ => None,
        }
    }

    #[must_use]
    pub const fn allows_late_join(self) -> bool {
        matches!(self, Self::WaitingForPlayers | Self::Countdown)
    }

    #[must_use]
    pub const fn is_combat_active(self) -> bool {
        matches!(self, Self::InFlight | Self::Active)
    }
}

/// Deterministic configuration for [`MatchPhaseFsm`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchPhaseConfig {
    pub min_players: u16,
    pub countdown_duration_ms: u32,
    pub in_flight_duration_ms: u32,
    pub celebration_duration_ms: u32,
    pub resetting_duration_ms: u32,
    pub tick_rate_hz: u16,
}

impl Default for MatchPhaseConfig {
    fn default() -> Self {
        Self {
            min_players: 2,
            countdown_duration_ms: 15_000,
            in_flight_duration_ms: 30_000,
            celebration_duration_ms: 10_000,
            resetting_duration_ms: 3_000,
            tick_rate_hz: 60,
        }
    }
}

/// Population snapshot passed to [`MatchPhaseFsm::step_ms`] on each tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MatchPopulation {
    pub connected_players: u16,
    pub alive_players: u16,
    pub alive_squads: Option<u16>,
}

impl MatchPopulation {
    #[must_use]
    pub const fn solo(connected_players: u16, alive_players: u16) -> Self {
        Self {
            connected_players,
            alive_players,
            alive_squads: None,
        }
    }

    #[must_use]
    pub const fn squads(connected_players: u16, alive_players: u16, alive_squads: u16) -> Self {
        Self {
            connected_players,
            alive_players,
            alive_squads: Some(alive_squads),
        }
    }
}

/// Reason a match phase transition occurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransitionReason {
    MinPlayersReached,
    PlayersDroppedBelowMinimum,
    CountdownExpired,
    FlightExpired,
    LastSurvivorOrSquad,
    AllPlayersEliminated,
    CelebrationExpired,
    ResetComplete,
}

/// Emitted whenever [`MatchPhaseFsm`] transitions between phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhaseTransition {
    pub from: MatchPhase,
    pub to: MatchPhase,
    pub reason: TransitionReason,
}

/// Zero-allocation, `Copy` authoritative Battle Royale match phase state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchPhaseFsm {
    config: MatchPhaseConfig,
    phase: MatchPhase,
    phase_elapsed_ms: u64,
    total_match_ms: u64,
    match_id: u64,
    tick_count: u64,
    tick_remainder: u64,
}

impl MatchPhaseFsm {
    #[must_use]
    pub const fn new(config: MatchPhaseConfig) -> Self {
        Self {
            config,
            phase: MatchPhase::WaitingForPlayers,
            phase_elapsed_ms: 0,
            total_match_ms: 0,
            match_id: 1,
            tick_count: 0,
            tick_remainder: 0,
        }
    }

    #[must_use]
    pub const fn phase(&self) -> MatchPhase {
        self.phase
    }

    #[must_use]
    pub const fn config(&self) -> MatchPhaseConfig {
        self.config
    }

    #[must_use]
    pub const fn phase_elapsed_ms(&self) -> u64 {
        self.phase_elapsed_ms
    }

    #[must_use]
    pub const fn total_match_ms(&self) -> u64 {
        self.total_match_ms
    }

    #[must_use]
    pub const fn match_id(&self) -> u64 {
        self.match_id
    }

    #[must_use]
    pub const fn tick_count(&self) -> u64 {
        self.tick_count
    }

    #[must_use]
    pub const fn remaining_phase_ms(&self) -> u64 {
        let duration = match self.phase {
            MatchPhase::Countdown => self.config.countdown_duration_ms as u64,
            MatchPhase::InFlight => self.config.in_flight_duration_ms as u64,
            MatchPhase::VictoryCelebration => self.config.celebration_duration_ms as u64,
            MatchPhase::Resetting => self.config.resetting_duration_ms as u64,
            MatchPhase::WaitingForPlayers | MatchPhase::Active => return 0,
        };
        duration.saturating_sub(self.phase_elapsed_ms)
    }

    /// Advances the state machine by `dt_ms` milliseconds.
    ///
    /// Returns `None` without mutating state when `dt_ms == 0`.
    pub fn step_ms(&mut self, dt_ms: u32, pop: MatchPopulation) -> Option<PhaseTransition> {
        if dt_ms == 0 {
            return None;
        }

        self.step_elapsed_ms(u64::from(dt_ms), 1, pop)
    }

    /// Advances the state machine by `ticks` fixed-rate server ticks.
    ///
    /// Preserves sub-millisecond fractional remainders across calls and avoids
    /// `u32` truncation on large tick batches. Returns `None` without mutating
    /// state when `ticks == 0` or `tick_rate_hz == 0`.
    pub fn step_ticks(&mut self, ticks: u32, pop: MatchPopulation) -> Option<PhaseTransition> {
        if ticks == 0 || self.config.tick_rate_hz == 0 {
            return None;
        }

        let hz = u64::from(self.config.tick_rate_hz);
        let total_num = u64::from(ticks)
            .saturating_mul(1_000)
            .saturating_add(self.tick_remainder);
        let dt_ms = total_num / hz;
        self.tick_remainder = total_num % hz;

        self.step_elapsed_ms(dt_ms, u64::from(ticks), pop)
    }

    fn step_elapsed_ms(
        &mut self,
        dt_ms: u64,
        ticks: u64,
        pop: MatchPopulation,
    ) -> Option<PhaseTransition> {
        self.tick_count = self.tick_count.saturating_add(ticks);
        self.phase_elapsed_ms = self.phase_elapsed_ms.saturating_add(dt_ms);
        if self.phase != MatchPhase::WaitingForPlayers {
            self.total_match_ms = self.total_match_ms.saturating_add(dt_ms);
        }

        let min_players = self.effective_min_players();

        match self.phase {
            MatchPhase::WaitingForPlayers => {
                if pop.connected_players >= min_players {
                    self.total_match_ms = 0;
                    Some(
                        self.transition_to(
                            MatchPhase::Countdown,
                            TransitionReason::MinPlayersReached,
                        ),
                    )
                } else {
                    None
                }
            }
            MatchPhase::Countdown => {
                if pop.connected_players < min_players {
                    self.total_match_ms = 0;
                    Some(self.transition_to(
                        MatchPhase::WaitingForPlayers,
                        TransitionReason::PlayersDroppedBelowMinimum,
                    ))
                } else if self.phase_elapsed_ms >= u64::from(self.config.countdown_duration_ms) {
                    Some(
                        self.transition_to(
                            MatchPhase::InFlight,
                            TransitionReason::CountdownExpired,
                        ),
                    )
                } else {
                    None
                }
            }
            MatchPhase::InFlight => {
                if let Some(reason) = Self::check_win_or_elimination(pop) {
                    Some(self.transition_to(MatchPhase::VictoryCelebration, reason))
                } else if self.phase_elapsed_ms >= u64::from(self.config.in_flight_duration_ms) {
                    Some(self.transition_to(MatchPhase::Active, TransitionReason::FlightExpired))
                } else {
                    None
                }
            }
            MatchPhase::Active => Self::check_win_or_elimination(pop)
                .map(|reason| self.transition_to(MatchPhase::VictoryCelebration, reason)),
            MatchPhase::VictoryCelebration => {
                if self.phase_elapsed_ms >= u64::from(self.config.celebration_duration_ms) {
                    Some(
                        self.transition_to(
                            MatchPhase::Resetting,
                            TransitionReason::CelebrationExpired,
                        ),
                    )
                } else {
                    None
                }
            }
            MatchPhase::Resetting => {
                if self.phase_elapsed_ms >= u64::from(self.config.resetting_duration_ms) {
                    self.match_id = self.match_id.saturating_add(1);
                    self.total_match_ms = 0;
                    Some(self.transition_to(
                        MatchPhase::WaitingForPlayers,
                        TransitionReason::ResetComplete,
                    ))
                } else {
                    None
                }
            }
        }
    }

    const fn effective_min_players(&self) -> u16 {
        if self.config.min_players == 0 {
            1
        } else {
            self.config.min_players
        }
    }

    const fn check_win_or_elimination(pop: MatchPopulation) -> Option<TransitionReason> {
        if pop.alive_players == 0 {
            return Some(TransitionReason::AllPlayersEliminated);
        }
        match pop.alive_squads {
            Some(squads) if squads <= 1 => Some(TransitionReason::LastSurvivorOrSquad),
            Some(_) => None,
            None if pop.alive_players <= 1 => Some(TransitionReason::LastSurvivorOrSquad),
            None => None,
        }
    }

    fn transition_to(&mut self, next: MatchPhase, reason: TransitionReason) -> PhaseTransition {
        let from = self.phase;
        self.phase = next;
        self.phase_elapsed_ms = 0;
        PhaseTransition {
            from,
            to: next,
            reason,
        }
    }
}

impl Default for MatchPhaseFsm {
    fn default() -> Self {
        Self::new(MatchPhaseConfig::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> MatchPhaseConfig {
        MatchPhaseConfig {
            min_players: 4,
            countdown_duration_ms: 5_000,
            in_flight_duration_ms: 10_000,
            celebration_duration_ms: 3_000,
            resetting_duration_ms: 2_000,
            tick_rate_hz: 50,
        }
    }

    #[test]
    fn fsm_is_copy_and_small() {
        fn assert_copy<T: Copy>() {}
        assert_copy::<MatchPhaseFsm>();
        assert_copy::<MatchPhase>();
        assert_copy::<MatchPhaseConfig>();
        assert_copy::<MatchPopulation>();
        assert_copy::<PhaseTransition>();
    }

    #[test]
    fn phase_wire_roundtrip_and_helpers() {
        for raw in 0..=5u8 {
            let phase = MatchPhase::from_u8(raw).expect("valid phase byte");
            assert_eq!(phase.as_u8(), raw);
        }
        assert_eq!(MatchPhase::from_u8(6), None);
        assert!(MatchPhase::WaitingForPlayers.allows_late_join());
        assert!(MatchPhase::Countdown.allows_late_join());
        assert!(!MatchPhase::InFlight.allows_late_join());
        assert!(!MatchPhase::Active.allows_late_join());
        assert!(MatchPhase::InFlight.is_combat_active());
        assert!(MatchPhase::Active.is_combat_active());
        assert!(!MatchPhase::WaitingForPlayers.is_combat_active());
    }

    #[test]
    fn full_lifecycle_solo_win_and_reset() {
        let mut fsm = MatchPhaseFsm::new(test_config());
        assert_eq!(fsm.phase(), MatchPhase::WaitingForPlayers);
        assert_eq!(fsm.match_id(), 1);

        // Below min_players: stays WaitingForPlayers
        assert_eq!(fsm.step_ms(1_000, MatchPopulation::solo(3, 3)), None);
        assert_eq!(fsm.phase(), MatchPhase::WaitingForPlayers);

        // Reaches min_players: transitions to Countdown
        let tr = fsm.step_ms(100, MatchPopulation::solo(4, 4));
        assert_eq!(
            tr,
            Some(PhaseTransition {
                from: MatchPhase::WaitingForPlayers,
                to: MatchPhase::Countdown,
                reason: TransitionReason::MinPlayersReached,
            })
        );
        assert_eq!(fsm.phase(), MatchPhase::Countdown);
        assert_eq!(fsm.phase_elapsed_ms(), 0);
        assert_eq!(fsm.remaining_phase_ms(), 5_000);

        // Advance partway through countdown
        assert_eq!(fsm.step_ms(4_999, MatchPopulation::solo(4, 4)), None);
        assert_eq!(fsm.remaining_phase_ms(), 1);

        // Expire countdown -> InFlight
        let tr = fsm.step_ms(1, MatchPopulation::solo(4, 4));
        assert_eq!(
            tr,
            Some(PhaseTransition {
                from: MatchPhase::Countdown,
                to: MatchPhase::InFlight,
                reason: TransitionReason::CountdownExpired,
            })
        );
        assert_eq!(fsm.phase(), MatchPhase::InFlight);
        assert_eq!(fsm.remaining_phase_ms(), 10_000);

        // Expire InFlight -> Active
        assert_eq!(fsm.step_ms(5_000, MatchPopulation::solo(4, 4)), None);
        let tr = fsm.step_ms(5_000, MatchPopulation::solo(4, 4));
        assert_eq!(
            tr,
            Some(PhaseTransition {
                from: MatchPhase::InFlight,
                to: MatchPhase::Active,
                reason: TransitionReason::FlightExpired,
            })
        );
        assert_eq!(fsm.phase(), MatchPhase::Active);

        // Combat active with 2+ survivors: stays Active
        assert_eq!(fsm.step_ms(2_000, MatchPopulation::solo(4, 2)), None);
        assert_eq!(fsm.phase(), MatchPhase::Active);

        // Last survivor -> VictoryCelebration
        let tr = fsm.step_ms(16, MatchPopulation::solo(4, 1));
        assert_eq!(
            tr,
            Some(PhaseTransition {
                from: MatchPhase::Active,
                to: MatchPhase::VictoryCelebration,
                reason: TransitionReason::LastSurvivorOrSquad,
            })
        );
        assert_eq!(fsm.phase(), MatchPhase::VictoryCelebration);
        assert_eq!(fsm.remaining_phase_ms(), 3_000);

        // Celebration expires -> Resetting
        let tr = fsm.step_ms(3_000, MatchPopulation::solo(4, 1));
        assert_eq!(
            tr,
            Some(PhaseTransition {
                from: MatchPhase::VictoryCelebration,
                to: MatchPhase::Resetting,
                reason: TransitionReason::CelebrationExpired,
            })
        );
        assert_eq!(fsm.phase(), MatchPhase::Resetting);

        // Reset completes -> WaitingForPlayers with incremented match_id
        let tr = fsm.step_ms(2_000, MatchPopulation::solo(0, 0));
        assert_eq!(
            tr,
            Some(PhaseTransition {
                from: MatchPhase::Resetting,
                to: MatchPhase::WaitingForPlayers,
                reason: TransitionReason::ResetComplete,
            })
        );
        assert_eq!(fsm.phase(), MatchPhase::WaitingForPlayers);
        assert_eq!(fsm.match_id(), 2);
        assert_eq!(fsm.phase_elapsed_ms(), 0);
        assert_eq!(fsm.total_match_ms(), 0);
    }

    #[test]
    fn countdown_aborts_when_players_drop_below_minimum() {
        let mut fsm = MatchPhaseFsm::new(test_config());
        assert!(fsm.step_ms(100, MatchPopulation::solo(4, 4)).is_some());
        assert_eq!(fsm.phase(), MatchPhase::Countdown);

        assert_eq!(fsm.step_ms(2_000, MatchPopulation::solo(4, 4)), None);

        let tr = fsm.step_ms(16, MatchPopulation::solo(3, 3));
        assert_eq!(
            tr,
            Some(PhaseTransition {
                from: MatchPhase::Countdown,
                to: MatchPhase::WaitingForPlayers,
                reason: TransitionReason::PlayersDroppedBelowMinimum,
            })
        );
        assert_eq!(fsm.phase(), MatchPhase::WaitingForPlayers);
        assert_eq!(fsm.phase_elapsed_ms(), 0);
    }

    #[test]
    fn squad_win_detection_and_all_eliminated_guard() {
        let mut cfg = test_config();
        cfg.countdown_duration_ms = 0;
        cfg.in_flight_duration_ms = 0;
        let mut fsm = MatchPhaseFsm::new(cfg);

        assert!(fsm.step_ms(16, MatchPopulation::squads(8, 8, 4)).is_some()); // -> Countdown
        assert!(fsm.step_ms(16, MatchPopulation::squads(8, 8, 4)).is_some()); // -> InFlight
        assert!(fsm.step_ms(16, MatchPopulation::squads(8, 8, 4)).is_some()); // -> Active

        // 3 alive players across 2 squads -> still Active
        assert_eq!(fsm.step_ms(16, MatchPopulation::squads(8, 3, 2)), None);

        // 3 alive players all in 1 remaining squad -> VictoryCelebration
        let tr = fsm.step_ms(16, MatchPopulation::squads(8, 3, 1));
        assert_eq!(
            tr,
            Some(PhaseTransition {
                from: MatchPhase::Active,
                to: MatchPhase::VictoryCelebration,
                reason: TransitionReason::LastSurvivorOrSquad,
            })
        );

        // Also verify simultaneous elimination (0 alive) triggers AllPlayersEliminated
        let mut fsm2 = MatchPhaseFsm::new(cfg);
        fsm2.step_ms(16, MatchPopulation::solo(4, 4));
        fsm2.step_ms(16, MatchPopulation::solo(4, 4));
        fsm2.step_ms(16, MatchPopulation::solo(4, 4));
        let tr2 = fsm2.step_ms(16, MatchPopulation::solo(4, 0));
        assert_eq!(
            tr2,
            Some(PhaseTransition {
                from: MatchPhase::Active,
                to: MatchPhase::VictoryCelebration,
                reason: TransitionReason::AllPlayersEliminated,
            })
        );
    }

    #[test]
    fn in_flight_win_detection_if_opponents_disconnect() {
        let mut cfg = test_config();
        cfg.countdown_duration_ms = 0;
        let mut fsm = MatchPhaseFsm::new(cfg);

        fsm.step_ms(16, MatchPopulation::solo(4, 4)); // -> Countdown
        fsm.step_ms(16, MatchPopulation::solo(4, 4)); // -> InFlight
        assert_eq!(fsm.phase(), MatchPhase::InFlight);

        let tr = fsm.step_ms(16, MatchPopulation::solo(1, 1));
        assert_eq!(
            tr,
            Some(PhaseTransition {
                from: MatchPhase::InFlight,
                to: MatchPhase::VictoryCelebration,
                reason: TransitionReason::LastSurvivorOrSquad,
            })
        );
    }

    #[test]
    fn zero_dt_and_overflow_guards() {
        let mut fsm = MatchPhaseFsm::new(test_config());

        // Zero dt is a strict no-op even if min_players is met
        assert_eq!(fsm.step_ms(0, MatchPopulation::solo(10, 10)), None);
        assert_eq!(fsm.phase(), MatchPhase::WaitingForPlayers);
        assert_eq!(fsm.tick_count(), 0);
        assert_eq!(fsm.phase_elapsed_ms(), 0);

        // Zero ticks is a strict no-op
        assert_eq!(fsm.step_ticks(0, MatchPopulation::solo(10, 10)), None);
        assert_eq!(fsm.phase(), MatchPhase::WaitingForPlayers);

        // u32::MAX dt does not overflow timers
        assert!(fsm.step_ms(u32::MAX, MatchPopulation::solo(4, 4)).is_some());
        assert!(fsm.step_ms(u32::MAX, MatchPopulation::solo(4, 4)).is_some());
        assert!(fsm.total_match_ms() >= u64::from(u32::MAX));

        // Zero tick_rate_hz is guarded against divide-by-zero
        let mut zero_hz_cfg = test_config();
        zero_hz_cfg.tick_rate_hz = 0;
        let mut fsm_zero_hz = MatchPhaseFsm::new(zero_hz_cfg);
        assert_eq!(
            fsm_zero_hz.step_ticks(10, MatchPopulation::solo(4, 4)),
            None
        );

        // Zero min_players in config is clamped to at least 1
        let mut zero_min_cfg = test_config();
        zero_min_cfg.min_players = 0;
        let mut fsm_zero_min = MatchPhaseFsm::new(zero_min_cfg);
        assert_eq!(fsm_zero_min.step_ms(16, MatchPopulation::solo(0, 0)), None);
        assert!(fsm_zero_min
            .step_ms(16, MatchPopulation::solo(1, 1))
            .is_some());
    }

    #[test]
    fn step_ticks_deterministic_timing() {
        let mut fsm = MatchPhaseFsm::new(test_config()); // 50 Hz -> 20ms/tick
        assert!(fsm.step_ticks(1, MatchPopulation::solo(4, 4)).is_some());
        assert_eq!(fsm.phase(), MatchPhase::Countdown);

        // 249 ticks * 20ms = 4980ms < 5000ms
        assert_eq!(fsm.step_ticks(249, MatchPopulation::solo(4, 4)), None);
        assert_eq!(fsm.remaining_phase_ms(), 20);
        assert_eq!(fsm.tick_count(), 250);

        // 1 more tick -> 5000ms -> InFlight
        let tr = fsm.step_ticks(1, MatchPopulation::solo(4, 4));
        assert_eq!(
            tr,
            Some(PhaseTransition {
                from: MatchPhase::Countdown,
                to: MatchPhase::InFlight,
                reason: TransitionReason::CountdownExpired,
            })
        );
        assert_eq!(fsm.tick_count(), 251);
    }

    #[test]
    fn step_ticks_default_60hz_preserves_fractional_ms() {
        let mut single = MatchPhaseFsm::default(); // 60 Hz, 15_000ms countdown
        let mut batched = MatchPhaseFsm::default();
        let pop = MatchPopulation::solo(2, 2);

        assert!(single.step_ticks(1, pop).is_some());
        assert!(batched.step_ticks(1, pop).is_some());
        assert_eq!(single.phase(), MatchPhase::Countdown);
        assert_eq!(batched.phase(), MatchPhase::Countdown);

        // 899 single-tick calls must equal one 899-tick batch (14_983 ms)
        for _ in 0..899 {
            assert_eq!(single.step_ticks(1, pop), None);
        }
        assert_eq!(batched.step_ticks(899, pop), None);
        assert_eq!(single.total_match_ms(), batched.total_match_ms());
        assert_eq!(single.phase_elapsed_ms(), batched.phase_elapsed_ms());
        assert_eq!(single.tick_count(), batched.tick_count());

        // 900th tick completes 15_000 ms and expires Countdown -> InFlight
        let tr_single = single.step_ticks(1, pop);
        let tr_batched = batched.step_ticks(1, pop);
        assert_eq!(
            tr_single,
            Some(PhaseTransition {
                from: MatchPhase::Countdown,
                to: MatchPhase::InFlight,
                reason: TransitionReason::CountdownExpired,
            })
        );
        assert_eq!(tr_single, tr_batched);
        assert_eq!(single.total_match_ms(), 15_000);
        assert_eq!(single.total_match_ms(), batched.total_match_ms());
        assert_eq!(single.tick_count(), 901);
        assert_eq!(batched.tick_count(), 901);
    }

    #[test]
    fn step_ticks_above_1000hz_counts_ticks_and_accumulates_sub_ms() {
        let mut cfg = test_config();
        cfg.tick_rate_hz = 2_000; // 0.5 ms per tick
        cfg.countdown_duration_ms = 10;

        let mut single = MatchPhaseFsm::new(cfg);
        let mut batched = MatchPhaseFsm::new(cfg);
        let pop = MatchPopulation::solo(4, 4);

        // Enter Countdown
        assert!(single.step_ms(1, pop).is_some());
        assert!(batched.step_ms(1, pop).is_some());

        // 1 tick at 2000 Hz is 0.5 ms (< 1 ms): tick_count still advances
        assert_eq!(single.step_ticks(1, pop), None);
        assert_eq!(single.tick_count(), 2);
        assert_eq!(single.phase_elapsed_ms(), 0);

        // 2nd tick completes 1 ms
        assert_eq!(single.step_ticks(1, pop), None);
        assert_eq!(single.tick_count(), 3);
        assert_eq!(single.phase_elapsed_ms(), 1);

        // Remaining 18 ticks (total 20 ticks = 10 ms) expire Countdown
        for _ in 0..17 {
            assert_eq!(single.step_ticks(1, pop), None);
        }
        let tr_single = single.step_ticks(1, pop);
        let tr_batched = batched.step_ticks(20, pop);
        assert_eq!(
            tr_single,
            Some(PhaseTransition {
                from: MatchPhase::Countdown,
                to: MatchPhase::InFlight,
                reason: TransitionReason::CountdownExpired,
            })
        );
        assert_eq!(tr_single, tr_batched);
        assert_eq!(single.total_match_ms(), 10);
        assert_eq!(batched.total_match_ms(), 10);
    }

    #[test]
    fn step_ticks_large_batch_does_not_truncate_to_u32() {
        let mut cfg = test_config();
        cfg.tick_rate_hz = 1; // 1_000 ms per tick
        cfg.countdown_duration_ms = u32::MAX;
        let mut fsm = MatchPhaseFsm::new(cfg);
        let pop = MatchPopulation::solo(4, 4);

        // Enter Countdown
        assert!(fsm.step_ms(1, pop).is_some());
        assert_eq!(fsm.phase(), MatchPhase::Countdown);

        // u32::MAX ticks at 1 Hz = 4_294_967_295_000 ms (must not truncate to u32::MAX)
        let tr = fsm.step_ticks(u32::MAX, pop);
        assert_eq!(
            tr,
            Some(PhaseTransition {
                from: MatchPhase::Countdown,
                to: MatchPhase::InFlight,
                reason: TransitionReason::CountdownExpired,
            })
        );
        assert_eq!(fsm.total_match_ms(), u64::from(u32::MAX) * 1_000);
        assert_eq!(fsm.tick_count(), 1 + u64::from(u32::MAX));
    }
}

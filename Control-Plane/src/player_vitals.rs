//! Authoritative zero-allocation player vitals, stamina, bleeding, and radiation FSM.
//!
//! Mirrors S.T.A.L.K.E.R. 2 Zone Royale mechanics and `Shared/GameTypes.hpp` invariants.

pub const MAX_HEALTH: f32 = 100.0;
pub const MAX_ARMOR: f32 = 100.0;
pub const MAX_STAMINA: f32 = 100.0;
pub const MAX_RADIATION: f32 = 100.0;
pub const MAX_BLEED_STACKS: u8 = 4;

/// Matches `Shared/GameTypes.hpp` (`kSlideStaminaCost = 18`).
pub const SLIDE_STAMINA_COST: f32 = 18.0;
/// Matches `Shared/GameTypes.hpp` (`kSlideCancelStaminaCost = 12`).
pub const SLIDE_CANCEL_STAMINA_COST: f32 = 12.0;

pub const SPRINT_STAMINA_DRAIN_PER_SEC: f32 = 14.0;
pub const STAMINA_REGEN_PER_SEC: f32 = 18.0;

pub const BLEED_DAMAGE_PER_STACK_PER_SEC: f32 = 2.5;
pub const BLEED_STACK_DECAY_SECS: f32 = 12.0;

pub const RADIATION_DECAY_PER_SEC: f32 = 0.5;
pub const RADIATION_DAMAGE_THRESHOLD: f32 = 25.0;
pub const RADIATION_DAMAGE_PER_SEC_AT_MAX: f32 = 8.0;

pub const DOWNED_BLEEDOUT_SECS: f32 = 30.0;
pub const DOWNED_HP_ON_REVIVE: f32 = 35.0;

/// Matches `Shared/GameTypes.hpp` `StanceFlags` bitmasks.
pub const FLAG_NONE: u16 = 0;
pub const FLAG_SPRINTING: u16 = 1 << 1;
pub const FLAG_SLIDING: u16 = 1 << 2;
pub const FLAG_SLIDE_CANCEL: u16 = 1 << 3;
pub const FLAG_DEAD: u16 = 1 << 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifeState {
    Alive,
    Downed,
    Dead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VitalsError {
    NonFiniteInput,
    NegativeInput,
    InvalidState,
    InsufficientStamina,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerVitals {
    pub health: f32,
    pub armor: f32,
    pub stamina: f32,
    pub radiation: f32,
    pub bleed_stacks: u8,
    pub bleed_decay_timer: f32,
    pub downed_timer: f32,
    pub life_state: LifeState,
    pub stance_flags: u16,
}

impl Default for PlayerVitals {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn validate_non_negative_finite(val: f32) -> Result<f32, VitalsError> {
    if !val.is_finite() {
        return Err(VitalsError::NonFiniteInput);
    }
    if val < 0.0 {
        return Err(VitalsError::NegativeInput);
    }
    Ok(val)
}

impl PlayerVitals {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            health: MAX_HEALTH,
            armor: MAX_ARMOR,
            stamina: MAX_STAMINA,
            radiation: 0.0,
            bleed_stacks: 0,
            bleed_decay_timer: 0.0,
            downed_timer: 0.0,
            life_state: LifeState::Alive,
            stance_flags: FLAG_NONE,
        }
    }

    #[must_use]
    pub const fn is_alive(&self) -> bool {
        matches!(self.life_state, LifeState::Alive)
    }

    #[must_use]
    pub const fn is_downed(&self) -> bool {
        matches!(self.life_state, LifeState::Downed)
    }

    #[must_use]
    pub const fn is_dead(&self) -> bool {
        matches!(self.life_state, LifeState::Dead)
    }

    fn enter_downed(&mut self) {
        self.health = 0.0;
        self.life_state = LifeState::Downed;
        self.downed_timer = DOWNED_BLEEDOUT_SECS;
        self.stance_flags &= !(FLAG_SPRINTING | FLAG_SLIDING | FLAG_SLIDE_CANCEL);
    }

    fn enter_dead(&mut self) {
        self.health = 0.0;
        self.downed_timer = 0.0;
        self.bleed_stacks = 0;
        self.bleed_decay_timer = 0.0;
        self.life_state = LifeState::Dead;
        self.stance_flags = FLAG_DEAD;
    }

    pub fn apply_damage(
        &mut self,
        raw_damage: f32,
        armor_penetration: f32,
        bleed_stacks_added: u8,
    ) -> Result<LifeState, VitalsError> {
        let raw_damage = validate_non_negative_finite(raw_damage)?;
        let pen = validate_non_negative_finite(armor_penetration)?.min(1.0);

        match self.life_state {
            LifeState::Dead => Ok(LifeState::Dead),
            LifeState::Downed => {
                self.downed_timer -= raw_damage * 0.5;
                if self.downed_timer <= 0.0 {
                    self.enter_dead();
                }
                Ok(self.life_state)
            }
            LifeState::Alive => {
                let absorbed = if self.armor > 0.0 {
                    let potential = raw_damage * 0.5 * (1.0 - pen);
                    let taken = potential.min(self.armor);
                    self.armor -= taken;
                    taken
                } else {
                    0.0
                };

                let hp_damage = raw_damage - absorbed;
                self.health -= hp_damage;

                if bleed_stacks_added > 0 {
                    self.bleed_stacks = self
                        .bleed_stacks
                        .saturating_add(bleed_stacks_added)
                        .min(MAX_BLEED_STACKS);
                    self.bleed_decay_timer = BLEED_STACK_DECAY_SECS;
                }

                if self.health <= 0.0 {
                    self.enter_downed();
                }
                Ok(self.life_state)
            }
        }
    }

    pub fn apply_true_damage(&mut self, damage: f32) -> Result<LifeState, VitalsError> {
        let damage = validate_non_negative_finite(damage)?;

        match self.life_state {
            LifeState::Dead => Ok(LifeState::Dead),
            LifeState::Downed => {
                self.downed_timer -= damage * 0.5;
                if self.downed_timer <= 0.0 {
                    self.enter_dead();
                }
                Ok(self.life_state)
            }
            LifeState::Alive => {
                self.health -= damage;
                if self.health <= 0.0 {
                    self.enter_downed();
                }
                Ok(self.life_state)
            }
        }
    }

    pub fn apply_radiation(&mut self, rads: f32) -> Result<f32, VitalsError> {
        let rads = validate_non_negative_finite(rads)?;
        if self.is_dead() {
            return Err(VitalsError::InvalidState);
        }
        self.radiation = (self.radiation + rads).min(MAX_RADIATION);
        Ok(self.radiation)
    }

    pub fn apply_medkit(
        &mut self,
        heal_amount: f32,
        stops_bleed: bool,
    ) -> Result<f32, VitalsError> {
        let heal_amount = validate_non_negative_finite(heal_amount)?;
        if !self.is_alive() {
            return Err(VitalsError::InvalidState);
        }
        self.health = (self.health + heal_amount).min(MAX_HEALTH);
        if stops_bleed {
            self.bleed_stacks = 0;
            self.bleed_decay_timer = 0.0;
        }
        Ok(self.health)
    }

    pub fn apply_bandage(
        &mut self,
        heal_amount: f32,
        stacks_removed: u8,
    ) -> Result<u8, VitalsError> {
        let heal_amount = validate_non_negative_finite(heal_amount)?;
        if !self.is_alive() {
            return Err(VitalsError::InvalidState);
        }
        self.bleed_stacks = self.bleed_stacks.saturating_sub(stacks_removed);
        if self.bleed_stacks == 0 {
            self.bleed_decay_timer = 0.0;
        }
        self.health = (self.health + heal_amount).min(MAX_HEALTH);
        Ok(self.bleed_stacks)
    }

    pub fn apply_antirad(&mut self, rad_reduction: f32) -> Result<f32, VitalsError> {
        let rad_reduction = validate_non_negative_finite(rad_reduction)?;
        if self.is_dead() {
            return Err(VitalsError::InvalidState);
        }
        self.radiation = (self.radiation - rad_reduction).max(0.0);
        Ok(self.radiation)
    }

    pub fn try_consume_stamina(&mut self, cost: f32) -> Result<f32, VitalsError> {
        let cost = validate_non_negative_finite(cost)?;
        if !self.is_alive() {
            return Err(VitalsError::InvalidState);
        }
        if self.stamina < cost {
            return Err(VitalsError::InsufficientStamina);
        }
        self.stamina -= cost;
        Ok(self.stamina)
    }

    pub fn try_slide(&mut self) -> Result<f32, VitalsError> {
        let remaining = self.try_consume_stamina(SLIDE_STAMINA_COST)?;
        self.stance_flags |= FLAG_SLIDING;
        self.stance_flags &= !FLAG_SLIDE_CANCEL;
        Ok(remaining)
    }

    pub fn try_slide_cancel(&mut self) -> Result<f32, VitalsError> {
        let remaining = self.try_consume_stamina(SLIDE_CANCEL_STAMINA_COST)?;
        self.stance_flags &= !FLAG_SLIDING;
        self.stance_flags |= FLAG_SLIDE_CANCEL;
        Ok(remaining)
    }

    pub fn revive(&mut self) -> Result<LifeState, VitalsError> {
        if !self.is_downed() {
            return Err(VitalsError::InvalidState);
        }
        self.life_state = LifeState::Alive;
        self.health = DOWNED_HP_ON_REVIVE;
        self.downed_timer = 0.0;
        self.bleed_stacks = 0;
        self.bleed_decay_timer = 0.0;
        self.stance_flags &= !FLAG_DEAD;
        Ok(self.life_state)
    }

    pub fn tick(
        &mut self,
        dt_secs: f32,
        is_sprinting: bool,
        ambient_rad_per_sec: f32,
    ) -> Result<LifeState, VitalsError> {
        let dt_secs = validate_non_negative_finite(dt_secs)?;
        let ambient_rad_per_sec = validate_non_negative_finite(ambient_rad_per_sec)?;

        match self.life_state {
            LifeState::Dead => Ok(LifeState::Dead),
            LifeState::Downed => {
                let bleed_mult = 1.0 + 0.25 * (self.bleed_stacks as f32);
                self.downed_timer -= dt_secs * bleed_mult;
                if self.downed_timer <= 0.0 {
                    self.enter_dead();
                }
                Ok(self.life_state)
            }
            LifeState::Alive => {
                if dt_secs == 0.0 {
                    return Ok(LifeState::Alive);
                }

                // Stamina drain / regen
                if is_sprinting && self.stamina > 0.0 {
                    self.stamina = (self.stamina - SPRINT_STAMINA_DRAIN_PER_SEC * dt_secs).max(0.0);
                    if self.stamina > 0.0 {
                        self.stance_flags |= FLAG_SPRINTING;
                    } else {
                        self.stance_flags &= !FLAG_SPRINTING;
                    }
                } else {
                    self.stance_flags &= !FLAG_SPRINTING;
                    if !is_sprinting {
                        self.stamina =
                            (self.stamina + STAMINA_REGEN_PER_SEC * dt_secs).min(MAX_STAMINA);
                    }
                }

                // Radiation accumulation or passive decay
                if ambient_rad_per_sec > 0.0 {
                    self.radiation =
                        (self.radiation + ambient_rad_per_sec * dt_secs).min(MAX_RADIATION);
                } else {
                    self.radiation = (self.radiation - RADIATION_DECAY_PER_SEC * dt_secs).max(0.0);
                }

                let mut tick_damage = 0.0_f32;

                // Bleeding tick damage & natural clotting
                if self.bleed_stacks > 0 {
                    tick_damage +=
                        (self.bleed_stacks as f32) * BLEED_DAMAGE_PER_STACK_PER_SEC * dt_secs;
                    self.bleed_decay_timer -= dt_secs;
                    while self.bleed_stacks > 0 && self.bleed_decay_timer <= 0.0 {
                        self.bleed_stacks -= 1;
                        if self.bleed_stacks > 0 {
                            self.bleed_decay_timer += BLEED_STACK_DECAY_SECS;
                        } else {
                            self.bleed_decay_timer = 0.0;
                        }
                    }
                }

                // Radiation tick damage above threshold
                if self.radiation > RADIATION_DAMAGE_THRESHOLD {
                    let ratio = (self.radiation - RADIATION_DAMAGE_THRESHOLD)
                        / (MAX_RADIATION - RADIATION_DAMAGE_THRESHOLD);
                    tick_damage += ratio * RADIATION_DAMAGE_PER_SEC_AT_MAX * dt_secs;
                }

                if tick_damage > 0.0 {
                    self.health -= tick_damage;
                    if self.health <= 0.0 {
                        self.enter_downed();
                    }
                }

                Ok(self.life_state)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_semantics_and_default_invariants() {
        let v1 = PlayerVitals::new();
        let v2 = v1; // Must be Copy without move
        assert_eq!(v1, v2);
        assert_eq!(PlayerVitals::default(), v1);
        assert!(v1.is_alive());
        assert!(!v1.is_downed());
        assert!(!v1.is_dead());
        assert_eq!(v1.health, MAX_HEALTH);
        assert_eq!(v1.armor, MAX_ARMOR);
        assert_eq!(v1.stamina, MAX_STAMINA);
        assert_eq!(v1.radiation, 0.0);
        assert_eq!(v1.bleed_stacks, 0);
        assert_eq!(v1.stance_flags, FLAG_NONE);
    }

    #[test]
    fn guards_reject_nan_inf_and_negative_inputs() {
        let mut v = PlayerVitals::new();

        assert_eq!(
            v.apply_damage(f32::NAN, 0.0, 0),
            Err(VitalsError::NonFiniteInput)
        );
        assert_eq!(
            v.apply_damage(10.0, f32::INFINITY, 0),
            Err(VitalsError::NonFiniteInput)
        );
        assert_eq!(
            v.apply_damage(-5.0, 0.0, 0),
            Err(VitalsError::NegativeInput)
        );
        assert_eq!(
            v.apply_damage(10.0, -0.1, 0),
            Err(VitalsError::NegativeInput)
        );

        assert_eq!(
            v.apply_true_damage(f32::NEG_INFINITY),
            Err(VitalsError::NonFiniteInput)
        );
        assert_eq!(v.apply_true_damage(-1.0), Err(VitalsError::NegativeInput));

        assert_eq!(
            v.apply_radiation(f32::NAN),
            Err(VitalsError::NonFiniteInput)
        );
        assert_eq!(v.apply_radiation(-2.0), Err(VitalsError::NegativeInput));

        assert_eq!(
            v.apply_medkit(f32::INFINITY, true),
            Err(VitalsError::NonFiniteInput)
        );
        assert_eq!(
            v.apply_medkit(-10.0, false),
            Err(VitalsError::NegativeInput)
        );

        assert_eq!(
            v.apply_bandage(f32::NAN, 1),
            Err(VitalsError::NonFiniteInput)
        );
        assert_eq!(v.apply_bandage(-1.0, 1), Err(VitalsError::NegativeInput));

        assert_eq!(v.apply_antirad(f32::NAN), Err(VitalsError::NonFiniteInput));
        assert_eq!(v.apply_antirad(-5.0), Err(VitalsError::NegativeInput));

        assert_eq!(
            v.try_consume_stamina(f32::NAN),
            Err(VitalsError::NonFiniteInput)
        );
        assert_eq!(v.try_consume_stamina(-3.0), Err(VitalsError::NegativeInput));

        assert_eq!(
            v.tick(f32::NAN, false, 0.0),
            Err(VitalsError::NonFiniteInput)
        );
        assert_eq!(v.tick(-0.016, false, 0.0), Err(VitalsError::NegativeInput));
        assert_eq!(
            v.tick(0.016, false, f32::INFINITY),
            Err(VitalsError::NonFiniteInput)
        );
        assert_eq!(v.tick(0.016, false, -1.0), Err(VitalsError::NegativeInput));
    }

    #[test]
    fn armor_mitigation_and_bleed_stack_capping() {
        let mut v = PlayerVitals::new();
        // 40 raw damage with 0.0 penetration: armor absorbs 50% (20), health takes 20.
        let state = v.apply_damage(40.0, 0.0, 2).unwrap();
        assert_eq!(state, LifeState::Alive);
        assert!((v.armor - 80.0).abs() < 1e-4);
        assert!((v.health - 80.0).abs() < 1e-4);
        assert_eq!(v.bleed_stacks, 2);

        // Adding 5 more bleed stacks must cap at MAX_BLEED_STACKS (4)
        v.apply_damage(10.0, 1.0, 5).unwrap();
        assert_eq!(v.bleed_stacks, MAX_BLEED_STACKS);
        assert!((v.health - 70.0).abs() < 1e-4);
    }

    #[test]
    fn stamina_slide_and_sprint_regen() {
        let mut v = PlayerVitals::new();
        let rem = v.try_slide().unwrap();
        assert!((rem - (MAX_STAMINA - SLIDE_STAMINA_COST)).abs() < 1e-4);
        assert_ne!(v.stance_flags & FLAG_SLIDING, 0);

        let rem = v.try_slide_cancel().unwrap();
        assert!(
            (rem - (MAX_STAMINA - SLIDE_STAMINA_COST - SLIDE_CANCEL_STAMINA_COST)).abs() < 1e-4
        );
        assert_eq!(v.stance_flags & FLAG_SLIDING, 0);
        assert_ne!(v.stance_flags & FLAG_SLIDE_CANCEL, 0);

        // Drain stamina via sprinting
        v.stamina = 5.0;
        v.tick(1.0, true, 0.0).unwrap();
        assert_eq!(v.stamina, 0.0);
        assert_eq!(v.stance_flags & FLAG_SPRINTING, 0);
        assert_eq!(v.try_slide(), Err(VitalsError::InsufficientStamina));

        // Regenerate when not sprinting
        v.tick(2.0, false, 0.0).unwrap();
        assert!((v.stamina - 2.0 * STAMINA_REGEN_PER_SEC).abs() < 1e-4);
    }

    #[test]
    fn bleed_tick_damage_and_natural_clotting() {
        let mut v = PlayerVitals::new();
        v.apply_damage(0.0, 0.0, 2).unwrap();
        assert_eq!(v.bleed_stacks, 2);

        // 2 stacks * 2.5 dmg/s * 2.0s = 10.0 damage
        v.tick(2.0, false, 0.0).unwrap();
        assert!((v.health - 90.0).abs() < 1e-4);
        assert_eq!(v.bleed_stacks, 2);

        // Advance past BLEED_STACK_DECAY_SECS (12.0s total -> 10.0s more)
        v.tick(10.0, false, 0.0).unwrap();
        assert_eq!(v.bleed_stacks, 1);
    }

    #[test]
    fn radiation_accumulation_damage_and_antirad() {
        let mut v = PlayerVitals::new();
        // Below threshold: no rad damage, slow passive decay
        v.apply_radiation(20.0).unwrap();
        v.tick(2.0, false, 0.0).unwrap();
        assert!((v.radiation - 19.0).abs() < 1e-4);
        assert_eq!(v.health, MAX_HEALTH);

        // Above threshold: deals radiation tick damage
        v.apply_radiation(81.0).unwrap(); // clamped at 100.0
        assert_eq!(v.radiation, MAX_RADIATION);
        v.tick(1.0, false, 10.0).unwrap(); // ambient keeps it at 100.0
        assert!((v.health - (MAX_HEALTH - RADIATION_DAMAGE_PER_SEC_AT_MAX)).abs() < 1e-4);

        // Antirad clears radiation
        let after = v.apply_antirad(60.0).unwrap();
        assert!((after - 40.0).abs() < 1e-4);
    }

    #[test]
    fn medkit_and_bandage_usage_and_invalid_states() {
        let mut v = PlayerVitals::new();
        v.apply_damage(0.0, 0.0, 3).unwrap();
        v.apply_true_damage(40.0).unwrap();

        let stacks = v.apply_bandage(10.0, 2).unwrap();
        assert_eq!(stacks, 1);
        assert!((v.health - 70.0).abs() < 1e-4);

        let hp = v.apply_medkit(50.0, true).unwrap();
        assert_eq!(hp, MAX_HEALTH);
        assert_eq!(v.bleed_stacks, 0);
    }

    #[test]
    fn downed_revive_and_dead_transitions() {
        let mut v = PlayerVitals::new();
        v.stance_flags = FLAG_SPRINTING;

        // Fatal damage transitions Alive -> Downed
        let state = v.apply_true_damage(120.0).unwrap();
        assert_eq!(state, LifeState::Downed);
        assert!(v.is_downed());
        assert_eq!(v.health, 0.0);
        assert_eq!(v.stance_flags & FLAG_SPRINTING, 0);

        // Cannot sprint/slide/medkit while Downed
        assert_eq!(v.try_slide(), Err(VitalsError::InvalidState));
        assert_eq!(v.apply_medkit(25.0, true), Err(VitalsError::InvalidState));

        // Revive brings player back to Alive
        let revived = v.revive().unwrap();
        assert_eq!(revived, LifeState::Alive);
        assert_eq!(v.health, DOWNED_HP_ON_REVIVE);
        assert_eq!(v.bleed_stacks, 0);

        // Downed again, then bleedout timer expires -> Dead
        v.apply_true_damage(50.0).unwrap();
        assert!(v.is_downed());
        let final_state = v.tick(DOWNED_BLEEDOUT_SECS + 1.0, false, 0.0).unwrap();
        assert_eq!(final_state, LifeState::Dead);
        assert!(v.is_dead());
        assert_ne!(v.stance_flags & FLAG_DEAD, 0);

        // Dead cannot be revived or healed, and damage is idempotent
        assert_eq!(v.revive(), Err(VitalsError::InvalidState));
        assert_eq!(v.apply_antirad(10.0), Err(VitalsError::InvalidState));
        assert_eq!(v.apply_damage(50.0, 0.5, 1), Ok(LifeState::Dead));
        assert_eq!(v.tick(1.0, false, 5.0), Ok(LifeState::Dead));
    }

    #[test]
    fn downed_finisher_damage_and_zero_dt_tick() {
        let mut v = PlayerVitals::new();
        assert_eq!(v.tick(0.0, true, 5.0), Ok(LifeState::Alive));
        assert_eq!(v.stamina, MAX_STAMINA);

        v.apply_true_damage(100.0).unwrap();
        assert!(v.is_downed());
        // 60+ damage finishes a downed player (30s timer - 60*0.5 = 0 -> Dead)
        assert_eq!(v.apply_damage(60.0, 0.0, 0), Ok(LifeState::Dead));
        assert!(v.is_dead());
    }
}

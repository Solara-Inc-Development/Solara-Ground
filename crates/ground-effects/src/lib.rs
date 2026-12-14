//! Client-side active status potion effect state (`Speed`, `Strength`, `Regeneration`,
//! `Resistance`, `Night Vision`) for HUD badges, movement speed scaling, and night-vision lighting.

use ground_data::generated_effects::id as effect_id;

#[derive(Debug, Clone, Copy)]
pub struct ClientActiveEffect {
    pub effect_id: u32,
    pub amplifier: u8,
    pub remaining_secs: f32,
}

#[derive(Debug, Clone, Default)]
pub struct ClientEffects {
    active: Vec<ClientActiveEffect>,
}

impl ClientEffects {
    pub fn new() -> Self {
        Self { active: Vec::new() }
    }

    pub fn apply_or_refresh(&mut self, effect_id: u32, amplifier: u8, duration_ticks: i32) {
        let secs = (duration_ticks.max(0) as f32) * 0.05;
        if secs <= 0.0 {
            return;
        }
        if let Some(ex) = self.active.iter_mut().find(|e| e.effect_id == effect_id) {
            ex.amplifier = amplifier;
            ex.remaining_secs = secs;
        } else {
            self.active.push(ClientActiveEffect {
                effect_id,
                amplifier,
                remaining_secs: secs,
            });
        }
    }

    pub fn remove(&mut self, effect_id: u32) {
        self.active.retain(|e| e.effect_id != effect_id);
    }

    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    /// Steps countdown timers; returns `true` when integer displayed seconds or active set changed.
    pub fn step(&mut self, dt_secs: f32) -> bool {
        if self.active.is_empty() {
            return false;
        }
        let dt = dt_secs.clamp(0.0, 0.25);
        let mut ui_changed = false;
        let mut i = 0;
        while i < self.active.len() {
            let before = self.active[i].remaining_secs.ceil() as i32;
            self.active[i].remaining_secs -= dt;
            if self.active[i].remaining_secs <= 0.0 {
                self.active.swap_remove(i);
                ui_changed = true;
            } else {
                let after = self.active[i].remaining_secs.ceil() as i32;
                if after != before {
                    ui_changed = true;
                }
                i += 1;
            }
        }
        ui_changed
    }

    pub fn speed_multiplier(&self) -> f32 {
        let mut mul = 1.0f32;
        if let Some(e) = self.active.iter().find(|e| e.effect_id == effect_id::SPEED) {
            mul *= 1.0 + 0.20 * f32::from(e.amplifier + 1);
        }
        if let Some(e) = self
            .active
            .iter()
            .find(|e| e.effect_id == effect_id::SLOWNESS)
        {
            mul *= (1.0 - 0.15 * f32::from(e.amplifier + 1)).max(0.10);
        }
        mul
    }

    pub fn mining_speed_multiplier(&self, in_water: bool) -> f32 {
        let mut mul = 1.0f32;
        if let Some(e) = self.active.iter().find(|e| e.effect_id == effect_id::HASTE) {
            mul *= 1.0 + 0.20 * f32::from(e.amplifier + 1);
        } else if in_water
            && let Some(e) = self
                .active
                .iter()
                .find(|e| e.effect_id == effect_id::CONDUIT_POWER)
        {
            mul *= 1.0 + 0.20 * f32::from(e.amplifier + 1);
        }
        if let Some(e) = self
            .active
            .iter()
            .find(|e| e.effect_id == effect_id::MINING_FATIGUE)
        {
            mul *= match e.amplifier {
                0 => 0.30,
                1 => 0.09,
                _ => 0.01,
            };
        }
        mul
    }

    pub fn jump_velocity_bonus(&self) -> f32 {
        self.active
            .iter()
            .find(|e| e.effect_id == effect_id::JUMP_BOOST)
            .map_or(0.0, |e| 0.10 * f32::from(e.amplifier + 1))
    }

    pub fn has_slow_falling(&self) -> bool {
        self.active
            .iter()
            .any(|e| e.effect_id == effect_id::SLOW_FALLING)
    }

    pub fn has_night_vision(&self) -> bool {
        self.active
            .iter()
            .any(|e| e.effect_id == effect_id::NIGHT_VISION)
    }

    pub fn has_blindness_or_darkness(&self) -> bool {
        self.active
            .iter()
            .any(|e| matches!(e.effect_id, effect_id::BLINDNESS | effect_id::DARKNESS))
    }

    pub fn hud_badges(&self) -> Vec<(String, [u8; 4])> {
        self.active
            .iter()
            .map(|e| {
                let (tag, color) = ground_data::mob_effect_badge(e.effect_id);
                let secs = e.remaining_secs.ceil().max(1.0) as u32;
                (format!("{tag} {secs}S"), color)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_night_vision_and_hud_badges_update_cleanly() {
        let mut fx = ClientEffects::new();
        fx.apply_or_refresh(effect_id::SPEED, 0, 200);
        fx.apply_or_refresh(effect_id::NIGHT_VISION, 0, 40);
        assert!((fx.speed_multiplier() - 1.20).abs() < 1e-5);
        assert!(fx.has_night_vision());
        assert_eq!(fx.hud_badges().len(), 2);

        for _ in 0..10 {
            let _ = fx.step(0.25);
        }
        assert!(!fx.has_night_vision());
        assert_eq!(fx.hud_badges().len(), 1);
    }
}

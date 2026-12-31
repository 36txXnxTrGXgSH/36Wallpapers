//! Qualité automatique : la scène doit rester discrète sur n'importe quelle carte
//! graphique, y compris celle intégrée au processeur.
//!
//! On mesure le temps que la carte passe sur chaque image. Trop long : moins de points
//! calculés (l'image est agrandie ensuite), puis moins d'images par seconde. Quand la
//! carte se libère, on remonte, prudemment.

/// Un palier de qualité.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tier {
    /// Part de la définition calculée, en largeur et en hauteur.
    pub scale: f32,
    /// Images par seconde au plus.
    pub fps: u32,
}

pub const TIERS: [Tier; 7] = [
    Tier {
        scale: 1.0,
        fps: 240,
    },
    Tier {
        scale: 0.8,
        fps: 60,
    },
    Tier {
        scale: 0.65,
        fps: 60,
    },
    Tier {
        scale: 0.5,
        fps: 60,
    },
    Tier {
        scale: 0.5,
        fps: 30,
    },
    Tier {
        scale: 0.35,
        fps: 30,
    },
    Tier {
        scale: 0.25,
        fps: 24,
    },
];
/// Part de la carte graphique qu'une scène peut occuper.
const BUDGET: f32 = 0.30;
/// Dépassement toléré avant de baisser (s).
const PATIENCE: f32 = 0.6;
/// Calme exigé avant de remonter (s) ; double après chaque remontée manquée.
const FIRST_WAIT: f32 = 6.0;
const LONGEST_WAIT: f32 = 240.0;

#[derive(Debug, Clone)]
pub struct Pace {
    tier: usize,
    /// Temps de calcul lissé (s).
    cost: Option<f32>,
    heavy: f32,
    calm: f32,
    wait: f32,
    since_rise: f32,
}

impl Default for Pace {
    fn default() -> Self {
        Self::starting_at(0)
    }
}

impl Pace {
    pub fn starting_at(tier: usize) -> Self {
        Self {
            tier: tier.min(TIERS.len() - 1),
            cost: None,
            heavy: 0.0,
            calm: 0.0,
            wait: FIRST_WAIT,
            since_rise: f32::MAX,
        }
    }

    pub fn tier(&self) -> usize {
        self.tier
    }

    pub fn scale(&self) -> f32 {
        TIERS[self.tier].scale
    }

    /// Images par seconde à ne pas dépasser, sous la limite choisie par l'utilisateur.
    pub fn fps(&self, limit: u32) -> u32 {
        TIERS[self.tier].fps.min(limit.max(1))
    }

    /// Travail d'un palier par seconde, relatif au palier maximal.
    fn work(tier: usize, limit: u32) -> f32 {
        let t = TIERS[tier];
        #[allow(clippy::cast_precision_loss)]
        let fps = t.fps.min(limit.max(1)) as f32;
        // Une part du coût (envoi, agrandissement) ne dépend pas de la définition.
        (0.10 + 0.90 * t.scale * t.scale) * fps
    }

    /// Une image vient d'être mesurée : `cost` secondes de carte graphique, `dt` secondes
    /// depuis la précédente. Renvoie vrai si le palier a changé.
    pub fn measure(&mut self, cost: f32, dt: f32, limit: u32) -> bool {
        let dt = dt.clamp(0.0, 0.5);
        let old = self.cost.unwrap_or(cost);
        let cost = old + (cost - old) * (dt * 5.0).clamp(0.05, 1.0);
        self.cost = Some(cost);
        self.since_rise += dt;
        #[allow(clippy::cast_precision_loss)]
        let load = cost * self.fps(limit) as f32;
        if load > BUDGET {
            self.calm = 0.0;
            // Très au-dessus : on n'attend pas.
            self.heavy += dt * (load / BUDGET).clamp(1.0, 6.0);
            if self.heavy > PATIENCE && self.tier + 1 < TIERS.len() {
                if self.since_rise < 20.0 {
                    self.wait = (self.wait * 2.0).min(LONGEST_WAIT);
                }
                return self.go(self.tier + 1);
            }
            return false;
        }
        self.heavy = (self.heavy - dt).max(0.0);
        if self.tier == 0 {
            return false;
        }
        // Le palier du dessus tiendrait-il, avec un peu de marge ?
        let above = load * Self::work(self.tier - 1, limit) / Self::work(self.tier, limit);
        if above < BUDGET * 0.75 {
            self.calm += dt;
            if self.calm > self.wait {
                self.since_rise = 0.0;
                return self.go(self.tier - 1);
            }
        } else {
            self.calm = 0.0;
        }
        false
    }

    fn go(&mut self, tier: usize) -> bool {
        self.tier = tier;
        (self.cost, self.heavy, self.calm) = (None, 0.0, 0.0);
        true
    }
}

#[cfg(test)]
#[allow(clippy::cast_precision_loss)]
mod tests {
    use super::*;

    /// Carte dont une image pleine définition coûte `full` secondes.
    fn run(pace: &mut Pace, full: f32, seconds: f32) -> usize {
        let mut changes = 0;
        let mut t = 0.0;
        while t < seconds {
            let dt = 1.0 / pace.fps(60) as f32;
            let cost = full * (0.10 + 0.90 * pace.scale() * pace.scale());
            changes += usize::from(pace.measure(cost, dt, 60));
            t += dt;
        }
        changes
    }

    #[test]
    fn a_fast_card_stays_at_full_quality() {
        let mut pace = Pace::default();
        assert_eq!(run(&mut pace, 0.0015, 60.0), 0);
        assert_eq!(pace.tier(), 0);
    }

    #[test]
    fn a_slow_card_settles_within_its_budget() {
        let mut pace = Pace::default();
        run(&mut pace, 0.030, 10.0);
        let load = 0.030 * (0.10 + 0.90 * pace.scale().powi(2)) * pace.fps(60) as f32;
        assert!(load <= BUDGET * 1.01, "charge {load}");
        // Puis plus de va-et-vient visible.
        assert!(run(&mut pace, 0.030, 300.0) <= 4);
    }

    #[test]
    fn quality_returns_when_the_card_is_free() {
        let mut pace = Pace::default();
        run(&mut pace, 0.060, 10.0);
        assert!(pace.tier() > 2);
        run(&mut pace, 0.0015, 120.0);
        assert_eq!(pace.tier(), 0);
    }

    #[test]
    fn a_very_slow_card_reaches_the_floor_quickly() {
        let mut pace = Pace::default();
        run(&mut pace, 1.0, 4.0);
        assert_eq!(pace.tier(), TIERS.len() - 1);
    }
}

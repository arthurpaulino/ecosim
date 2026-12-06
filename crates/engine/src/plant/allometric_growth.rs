//! Bounded allometric height scaling, organ target allocation, and tissue turnover (`allometric-growth`).
//!
//! Sources: saturating biomechanical wood-to-height scaling (Chave et al. 2014), sink-limited reserve
//! downregulation (Körner 2015), mature reproductive/exudate carbon partitioning (Litton et al. 2007).
//! Limits: requires `organ_allocation`; height stays strictly below `max_height_m` while wood thickens;
//! does not kill stems on empty reserve (mortality is owned by `physiological-mortality`) and does not
//! calibrate local site growth pace without remeasurement data.
use super::*;

/// Biomechanical wood-mass-to-height scaling (decoupled from arbitrary nursery opening carbon
/// while remaining exact at `t = 0`), reserve-buffered growth, hydrological LAI scaling,
/// turgor-gated leaf expansion under soil water stress, root plasticity, mature reproductive
/// export, and smooth chronic-drought / shade leaf senescence.
pub const BIOMECHANICAL_GROWTH_MODEL: &str = "allometric-growth";

fn default_stem_wood_scale_mol_c() -> f64 {
    2.2
}
fn default_biomechanical_height_exponent() -> f64 {
    0.36
}
fn default_drought_shed_per_day() -> f64 {
    0.008
}
fn default_hydrological_lai_scaling() -> f64 {
    0.65
}
fn default_root_plasticity_exponent() -> f64 {
    0.75
}
fn default_mature_reproductive_fraction() -> f64 {
    0.35
}
fn default_wood_turnover_per_day() -> f64 {
    0.00015
}
fn default_shade_self_pruning_per_day() -> f64 {
    0.005
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AllometricGrowth {
    pub model: String,
    #[serde(default)]
    pub forms: BTreeMap<Form, AllometricRule>,
    #[serde(default)]
    pub species: Vec<SpeciesAllometryRule>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpeciesAllometryRule {
    pub leaf_profile: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taxon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(flatten)]
    pub rule: AllometricRule,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AllometricRule {
    pub max_height_m: f64,
    pub max_leaf_area_m2: f64,
    pub height_exponent: f64,
    pub leaf_area_exponent: f64,
    pub root_to_leaf_ratio: f64,
    pub leaf_turnover_per_day: f64,
    pub root_turnover_per_day: f64,
    pub max_reserve_fraction: f64,
    /// Optional wood-allometry leaf-area target (overrides height-based target when declared).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf_area_from_wood: Option<LeafAreaFromWood>,
    /// Biomechanical wood carbon scale (mol C) at ~1 m stature (scales with wood density).
    #[serde(default = "default_stem_wood_scale_mol_c")]
    pub stem_wood_scale_mol_c: f64,
    /// Biomechanical height–wood exponent (`W ∝ H^(1/β)`, default `0.36`).
    #[serde(default = "default_biomechanical_height_exponent")]
    pub biomechanical_height_exponent: f64,
    /// Maximum extra leaf senescence rate (d⁻¹) under severe soil drought (`β → 0`).
    #[serde(default = "default_drought_shed_per_day")]
    pub drought_shed_per_day: f64,
    /// Exponent scaling target leaf area by 365-day soil-water availability EMA
    /// (`water_stress_ema^p`, Eagleson hydrological canopy equilibrium).
    #[serde(default = "default_hydrological_lai_scaling")]
    pub hydrological_lai_scaling: f64,
    /// Exponent raising fine-root-to-leaf ratio under chronic drought
    /// (`root_to_leaf_ratio / water_stress_ema^q`, Thornley/Poorter functional equilibrium).
    #[serde(default = "default_root_plasticity_exponent")]
    pub root_plasticity_exponent: f64,
    /// Fraction of mature post-foliage/root growth surplus diverted into
    /// reproductive organs & rhizosphere exudation (Litton et al. 2007), ramping smoothly
    /// above `H / H_max = 0.25`.
    #[serde(default = "default_mature_reproductive_fraction")]
    pub mature_reproductive_fraction: f64,
    /// Daily turnover rate (d⁻¹) of living sapwood / twigs into dead wood.
    #[serde(default = "default_wood_turnover_per_day")]
    pub wood_turnover_per_day: f64,
    /// Daily self-pruning rate (d⁻¹) when shaded lower leaves earn negative net carbon.
    #[serde(default = "default_shade_self_pruning_per_day")]
    pub shade_self_pruning_per_day: f64,
}

/// Target one-sided leaf area as a power of wood carbon: `coefficient_m2 * wood_mol_c ^ exponent`,
/// never more than the rule's `max_leaf_area_m2`.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LeafAreaFromWood {
    pub coefficient_m2: f64,
    pub exponent: f64,
}

impl AllometricRule {
    /// Built-in form-level allometric bounds and turnover defaults.
    pub fn default_for_form(form: Form) -> Self {
        match form {
            Form::Tree => Self {
                max_height_m: 25.0,
                max_leaf_area_m2: 120.0,
                height_exponent: 0.30,
                leaf_area_exponent: 1.85,
                root_to_leaf_ratio: 0.80,
                leaf_turnover_per_day: 0.0018,
                root_turnover_per_day: 0.0020,
                max_reserve_fraction: 0.25,
                leaf_area_from_wood: None,
                stem_wood_scale_mol_c: 2.2,
                biomechanical_height_exponent: 0.36,
                drought_shed_per_day: 0.008,
                hydrological_lai_scaling: 0.65,
                root_plasticity_exponent: 0.75,
                mature_reproductive_fraction: 0.35,
                wood_turnover_per_day: 0.00015,
                shade_self_pruning_per_day: 0.005,
            },
            Form::Shrub => Self {
                max_height_m: 4.5,
                max_leaf_area_m2: 14.0,
                height_exponent: 0.30,
                leaf_area_exponent: 1.70,
                root_to_leaf_ratio: 0.85,
                leaf_turnover_per_day: 0.0022,
                root_turnover_per_day: 0.0022,
                max_reserve_fraction: 0.25,
                leaf_area_from_wood: None,
                stem_wood_scale_mol_c: 0.85,
                biomechanical_height_exponent: 0.38,
                drought_shed_per_day: 0.010,
                hydrological_lai_scaling: 0.65,
                root_plasticity_exponent: 0.70,
                mature_reproductive_fraction: 0.35,
                wood_turnover_per_day: 0.00020,
                shade_self_pruning_per_day: 0.006,
            },
            Form::Palm => Self {
                max_height_m: 12.0,
                max_leaf_area_m2: 22.0,
                height_exponent: 0.33,
                leaf_area_exponent: 1.50,
                root_to_leaf_ratio: 0.65,
                leaf_turnover_per_day: 0.0015,
                root_turnover_per_day: 0.0020,
                max_reserve_fraction: 0.25,
                leaf_area_from_wood: None,
                stem_wood_scale_mol_c: 2.5,
                biomechanical_height_exponent: 0.36,
                drought_shed_per_day: 0.006,
                hydrological_lai_scaling: 0.65,
                root_plasticity_exponent: 0.75,
                mature_reproductive_fraction: 0.35,
                wood_turnover_per_day: 0.00010,
                shade_self_pruning_per_day: 0.005,
            },
            Form::Sunflower => Self {
                max_height_m: 2.2,
                max_leaf_area_m2: 1.2,
                height_exponent: 0.35,
                leaf_area_exponent: 1.60,
                root_to_leaf_ratio: 0.45,
                leaf_turnover_per_day: 0.0080,
                root_turnover_per_day: 0.0080,
                max_reserve_fraction: 0.20,
                leaf_area_from_wood: None,
                stem_wood_scale_mol_c: 0.15,
                biomechanical_height_exponent: 0.42,
                drought_shed_per_day: 0.025,
                hydrological_lai_scaling: 0.65,
                root_plasticity_exponent: 0.50,
                mature_reproductive_fraction: 0.40,
                wood_turnover_per_day: 0.0,
                shade_self_pruning_per_day: 0.010,
            },
            Form::Bean => Self {
                max_height_m: 2.4,
                max_leaf_area_m2: 1.5,
                height_exponent: 0.35,
                leaf_area_exponent: 1.60,
                root_to_leaf_ratio: 0.40,
                leaf_turnover_per_day: 0.0080,
                root_turnover_per_day: 0.0080,
                max_reserve_fraction: 0.20,
                leaf_area_from_wood: None,
                stem_wood_scale_mol_c: 0.15,
                biomechanical_height_exponent: 0.42,
                drought_shed_per_day: 0.025,
                hydrological_lai_scaling: 0.65,
                root_plasticity_exponent: 0.50,
                mature_reproductive_fraction: 0.40,
                wood_turnover_per_day: 0.0,
                shade_self_pruning_per_day: 0.010,
            },
            Form::Sensitive => Self {
                max_height_m: 0.75,
                max_leaf_area_m2: 0.45,
                height_exponent: 0.33,
                leaf_area_exponent: 1.60,
                root_to_leaf_ratio: 0.50,
                leaf_turnover_per_day: 0.0060,
                root_turnover_per_day: 0.0060,
                max_reserve_fraction: 0.20,
                leaf_area_from_wood: None,
                stem_wood_scale_mol_c: 0.10,
                biomechanical_height_exponent: 0.42,
                drought_shed_per_day: 0.025,
                hydrological_lai_scaling: 0.65,
                root_plasticity_exponent: 0.50,
                mature_reproductive_fraction: 0.35,
                wood_turnover_per_day: 0.0,
                shade_self_pruning_per_day: 0.010,
            },
            Form::Grass => Self {
                max_height_m: 0.55,
                max_leaf_area_m2: 0.40,
                height_exponent: 0.35,
                leaf_area_exponent: 1.60,
                root_to_leaf_ratio: 1.10,
                leaf_turnover_per_day: 0.0040,
                root_turnover_per_day: 0.0040,
                max_reserve_fraction: 0.20,
                leaf_area_from_wood: None,
                stem_wood_scale_mol_c: 0.10,
                biomechanical_height_exponent: 0.42,
                drought_shed_per_day: 0.025,
                hydrological_lai_scaling: 0.65,
                root_plasticity_exponent: 0.50,
                mature_reproductive_fraction: 0.30,
                wood_turnover_per_day: 0.0,
                shade_self_pruning_per_day: 0.010,
            },
        }
    }

    pub fn validate(&self) -> Result<()> {
        if !positive(self.max_height_m)
            || !positive(self.max_leaf_area_m2)
            || !positive(self.height_exponent)
            || self.height_exponent > 1.0
            || !positive(self.leaf_area_exponent)
            || self.leaf_area_exponent > 4.0
            || !self.root_to_leaf_ratio.is_finite()
            || self.root_to_leaf_ratio < 0.0
            || !self.leaf_turnover_per_day.is_finite()
            || self.leaf_turnover_per_day < 0.0
            || self.leaf_turnover_per_day > 0.5
            || !self.root_turnover_per_day.is_finite()
            || self.root_turnover_per_day < 0.0
            || self.root_turnover_per_day > 0.5
            || !positive(self.max_reserve_fraction)
            || self.max_reserve_fraction > 5.0
            || !positive(self.stem_wood_scale_mol_c)
            || !positive(self.biomechanical_height_exponent)
            || self.biomechanical_height_exponent > 1.0
            || !self.drought_shed_per_day.is_finite()
            || !(0.0..=0.5).contains(&self.drought_shed_per_day)
            || !self.hydrological_lai_scaling.is_finite()
            || !(0.0..=3.0).contains(&self.hydrological_lai_scaling)
            || !self.root_plasticity_exponent.is_finite()
            || !(0.0..=3.0).contains(&self.root_plasticity_exponent)
            || !self.mature_reproductive_fraction.is_finite()
            || !(0.0..=0.95).contains(&self.mature_reproductive_fraction)
            || !self.wood_turnover_per_day.is_finite()
            || !(0.0..=0.05).contains(&self.wood_turnover_per_day)
            || !self.shade_self_pruning_per_day.is_finite()
            || !(0.0..=0.5).contains(&self.shade_self_pruning_per_day)
            || self.leaf_area_from_wood.is_some_and(|a| {
                !positive(a.coefficient_m2) || !positive(a.exponent) || a.exponent > 2.0
            })
        {
            return Err(Error::Invalid("allometric growth rule parameters"));
        }
        Ok(())
    }

    /// Biomechanical wood-mass-to-height curve (`allometric-growth`), continuous at `t = 0`
    /// while decoupling incremental height growth from arbitrary initial nursery wood mass.
    pub fn scaled_height(&self, basis: &HeightBasis) -> f64 {
        let h0 = basis.reference_height_m;
        if h0 >= self.max_height_m || basis.current_mol_c <= 0.0 {
            return h0.max(0.0);
        }
        let b = self.biomechanical_height_exponent;
        let cw = self.stem_wood_scale_mol_c;
        let w_eq0 = cw * (h0 * self.max_height_m / (self.max_height_m - h0)).powf(1.0 / b);
        let w_eff = (w_eq0 + (basis.current_mol_c - basis.reference_mol_c)).max(1e-9);
        let term = (w_eff / cw).powf(b);
        self.max_height_m * term / (self.max_height_m + term)
    }

    /// Target one-sided leaf area (m²) for a plant at `height_m`.
    pub fn target_leaf_area_m2(&self, height_m: f64) -> f64 {
        let u = (height_m / self.max_height_m).clamp(0.0, 1.0);
        self.max_leaf_area_m2 * u.powf(self.leaf_area_exponent)
    }

    /// Target one-sided leaf area (m²) from wood carbon where the rule declares that allometry,
    /// and from height otherwise.
    pub fn target_leaf_area(&self, height_m: f64, wood_mol_c: f64) -> f64 {
        match self.leaf_area_from_wood {
            Some(a) => {
                (a.coefficient_m2 * wood_mol_c.max(0.0).powf(a.exponent)).min(self.max_leaf_area_m2)
            }
            None => self.target_leaf_area_m2(height_m),
        }
    }

    /// Smooth photosynthetic/transpiration sink downregulation factor in `[0, 1]` as reserves
    /// approach `max_reserve_fraction * structural_mol_c`.
    pub fn sink_factor(&self, structural_mol_c: f64, reserve_mol_c: f64) -> f64 {
        let cap = self.max_reserve_fraction * structural_mol_c;
        if !positive(cap) {
            return 1.0;
        }
        let taper_start = 0.75 * cap;
        if reserve_mol_c <= taper_start {
            1.0
        } else if reserve_mol_c >= cap {
            0.0
        } else {
            ((cap - reserve_mol_c) / (cap - taper_start)).clamp(0.0, 1.0)
        }
    }
}

impl AllometricGrowth {
    pub fn validate(&self, has_organs: bool) -> Result<()> {
        if self.model != BIOMECHANICAL_GROWTH_MODEL {
            return Err(Error::Unsupported);
        }
        if !has_organs {
            return Err(Error::Invalid(
                "allometric growth requires organ_allocation (living-garden)",
            ));
        }
        for rule in self.forms.values() {
            rule.validate()?;
        }
        let mut seen = std::collections::BTreeSet::new();
        for entry in &self.species {
            if !seen.insert(entry.leaf_profile) {
                return Err(Error::Invalid(
                    "duplicate leaf_profile in allometric growth species rules",
                ));
            }
            entry.rule.validate()?;
        }
        Ok(())
    }

    /// The engine id of the declared version.
    pub fn version(&self) -> &'static str {
        BIOMECHANICAL_GROWTH_MODEL
    }

    pub fn rule_for(&self, form: Form, leaf_profile: Option<u32>) -> AllometricRule {
        if let Some(id) = leaf_profile
            && let Some(entry) = self.species.iter().find(|s| s.leaf_profile == id)
        {
            return entry.rule;
        }
        self.forms
            .get(&form)
            .copied()
            .unwrap_or_else(|| AllometricRule::default_for_form(form))
    }

    pub(super) fn scaled_height(&self, p: &Plant) -> f64 {
        let rule = self.rule_for(p.form, p.leaf_profile);
        rule.scaled_height(&p.height_basis())
    }

    pub(super) fn sink_factor(&self, p: &Plant) -> f64 {
        let rule = self.rule_for(p.form, p.leaf_profile);
        rule.sink_factor(p.structural_mol_c, p.reserve_mol_c)
    }

    /// Leaf carbon the plant can still add before it reaches its leaf-area target, which
    /// never exceeds the rule's ceiling. A flush is held to this, as growth is.
    pub(super) fn leaf_room_mol_c(&self, p: &Plant, allocation: &organs::Allocation) -> f64 {
        let Some(parts) = &p.organs else {
            return 0.0;
        };
        let rule = self.rule_for(p.form, p.leaf_profile);
        let height = self.scaled_height(p);
        let sla_c = p
            .profile_leaf_m2_per_mol_c
            .unwrap_or_else(|| allocation.leaf_m2_per_mol_leaf_c());
        (rule.target_leaf_area(height, parts.wood_mol_c) / sla_c - parts.leaf_mol_c).max(0.0)
    }

    /// Allocate non-structural reserve above the nominal 50% reserve buffer into leaf, root,
    /// wood, and mature reproductive/exudate sinks constrained by the plant's allometric targets.
    /// Returns `(actual_spend, construction_respiration, reproductive_residue_mol_c)`.
    pub(super) fn grow(
        &self,
        p: &mut Plant,
        allocation: &organs::Allocation,
        dormant: bool,
        soil_beta: f64,
        shaded_leaf_negative: bool,
    ) -> Result<(f64, f64, f64)> {
        let rule = self.rule_for(p.form, p.leaf_profile);
        let reserve_buffer = 0.5 * rule.max_reserve_fraction * p.structural_mol_c;
        let reserve_surplus = (p.reserve_mol_c - reserve_buffer).max(0.0);
        // Wood growth spends only reserve above the 50% buffer so respiration stays funded.
        // A well-watered plant (`soil_beta >= 0.5`) may additionally draw reserve down to a 30%
        // survival floor (>= 6% of structure for every form) to re-establish foliage/roots after
        // drought shedding, preventing wet-season canopy deadlock while staying above the 5% floor.
        let leaf_flush_budget = if !dormant && soil_beta >= 0.5 {
            let floor = 0.30 * rule.max_reserve_fraction * p.structural_mol_c;
            (p.reserve_mol_c - floor).max(0.0)
        } else {
            reserve_surplus
        };
        let budget = reserve_surplus;
        if budget <= 0.0 && leaf_flush_budget <= 0.0 {
            return Ok((0.0, 0.0, 0.0));
        }
        let height = self.scaled_height(p);
        let water_ema = p
            .bio_state
            .as_ref()
            .map_or(1.0, |b| b.water_stress_ema)
            .clamp(0.15, 1.0);
        let n_factor = p
            .bio_state
            .as_ref()
            .map_or(1.0, |b| b.nitrogen_factor)
            .clamp(0.1, 1.0);
        let sla_c = p
            .profile_leaf_m2_per_mol_c
            .unwrap_or_else(|| allocation.leaf_m2_per_mol_leaf_c());
        let yield_c = allocation.construction_yield();
        let parts = p
            .organs
            .as_mut()
            .ok_or(Error::Invalid("missing organ pools"))?;
        let hydro_scale = if rule.hydrological_lai_scaling > 0.0 {
            water_ema
                .powf(rule.hydrological_lai_scaling)
                .clamp(0.15, 1.0)
        } else {
            1.0
        };
        let target_leaf = (rule.target_leaf_area(height, parts.wood_mol_c) * hydro_scale) / sla_c;
        let eff_root_to_leaf = if rule.root_plasticity_exponent > 0.0 {
            rule.root_to_leaf_ratio
                / water_ema
                    .clamp(0.35, 1.0)
                    .powf(rule.root_plasticity_exponent)
        } else {
            rule.root_to_leaf_ratio
        };
        let target_root =
            eff_root_to_leaf * (rule.target_leaf_area(height, parts.wood_mol_c) / sla_c);

        let lr_budget = budget.max(leaf_flush_budget);
        let lr_cap = lr_budget * yield_c;
        let turgor = soil_beta.clamp(0.0, 1.0) * n_factor;
        let leaf_deficit = if dormant || shaded_leaf_negative {
            0.0
        } else {
            (target_leaf - parts.leaf_mol_c).max(0.0) * turgor
        };
        let root_deficit = (target_root - parts.root_mol_c).max(0.0);
        let lr_deficit = leaf_deficit + root_deficit;

        let (built_leaf, built_root) = if lr_deficit > 0.0 {
            let lr_built = lr_cap.min(lr_deficit);
            let leaf = lr_built * (leaf_deficit / lr_deficit);
            (leaf, lr_built - leaf)
        } else {
            (0.0, 0.0)
        };

        let wood_budget = (budget - (built_leaf + built_root) / yield_c).max(0.0);
        let remainder = wood_budget * yield_c;
        let repro_share = if rule.mature_reproductive_fraction > 0.0 {
            let u = (height / rule.max_height_m).clamp(0.0, 1.0);
            let maturity = ((u - 0.25) / 0.75).clamp(0.0, 1.0);
            rule.mature_reproductive_fraction * maturity
        } else {
            0.0
        };
        let built_repro = remainder * repro_share;
        let built_wood = remainder - built_repro;

        let built_total = built_leaf + built_root + built_wood + built_repro;
        let spend = (built_total / yield_c).min(lr_budget);
        let construction_resp = (spend - built_total).max(0.0);

        parts.leaf_mol_c += built_leaf;
        parts.root_mol_c += built_root;
        parts.wood_mol_c += built_wood;
        parts.construction_respiration_mol_c += construction_resp;
        p.structural_mol_c = parts.total();
        if let Some(bio) = &mut p.bio_state {
            bio.reproductive_export_mol_c += built_repro;
        }
        Ok((spend, construction_resp, built_repro))
    }

    /// Apply mass-conserving first-order leaf, fine-root, and sapwood/branch turnover for one step.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_turnover(
        &self,
        w: &World,
        next: &mut State,
        step_seconds: i64,
        track_leaf_litter: bool,
        soil_betas: Option<&[f64]>,
        shaded_negatives: Option<&[bool]>,
        sapwood_factor: f64,
    ) -> Result<()> {
        let dt_days = step_seconds as f64 / 86400.0;
        let mut nitrogen = next.nitrogen.take();
        for (idx, p) in next.plants.iter_mut().enumerate() {
            let rule = self.rule_for(p.form, p.leaf_profile);
            let drought_extra = if rule.drought_shed_per_day > 0.0 {
                let beta = soil_betas
                    .and_then(|b| b.get(idx).copied())
                    .unwrap_or(1.0)
                    .clamp(0.0, 1.0);
                if beta < 0.5 {
                    rule.drought_shed_per_day * (1.0 - 2.0 * beta)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let shade_extra = if rule.shade_self_pruning_per_day > 0.0
                && shaded_negatives
                    .and_then(|s| s.get(idx).copied())
                    .unwrap_or(false)
            {
                rule.shade_self_pruning_per_day
            } else {
                0.0
            };
            let eff_leaf_k = rule.leaf_turnover_per_day + drought_extra + shade_extra;
            let leaf_frac = if eff_leaf_k > 0.0 {
                1.0 - (-eff_leaf_k * dt_days).exp()
            } else {
                0.0
            };
            let root_frac = if rule.root_turnover_per_day > 0.0 {
                1.0 - (-rule.root_turnover_per_day * dt_days).exp()
            } else {
                0.0
            };
            let wood_frac = if rule.wood_turnover_per_day > 0.0 {
                1.0 - (-rule.wood_turnover_per_day * dt_days).exp()
            } else {
                0.0
            };
            if leaf_frac == 0.0 && root_frac == 0.0 && wood_frac == 0.0 {
                continue;
            }
            let key = w.litter_key(p)?;
            if leaf_frac > 0.0
                && p.organs
                    .as_ref()
                    .is_some_and(|parts| parts.leaf_mol_c > 0.0)
            {
                p.shed_leaves(leaf_frac, &mut nitrogen, key, track_leaf_litter)?;
            }
            if root_frac > 0.0
                && p.organs
                    .as_ref()
                    .is_some_and(|parts| parts.root_mol_c > 0.0)
            {
                p.shed_roots(root_frac, &mut nitrogen, key)?;
            }
            if wood_frac > 0.0
                && let Some(parts) = p.organs.as_ref()
                && parts.wood_mol_c > 0.0
            {
                let living_wood = if sapwood_factor > 0.0 {
                    parts
                        .wood_mol_c
                        .min(sapwood_factor * p.leaf_area_m2.max(0.0) * p.height_m.max(0.0))
                } else {
                    parts.wood_mol_c
                };
                let shed = living_wood * wood_frac;
                if shed > 0.0 {
                    p.shed_wood_amount(shed, &mut nitrogen, key)?;
                }
            }
        }
        next.nitrogen = nitrogen;
        Ok(())
    }
}

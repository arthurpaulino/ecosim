//! Explicit leaf, wood, and fine-root carbon organ pools (`organ-allocation`, `daily-net-allocation`).
//!
//! Organ partitioning and SLA-based leaf area follow Landsberg & Waring (1997,
//! `doi:10.1016/S0378-1127(97)00026-1`, §2 & Fig. 1); optional daily net allocation timing follows
//! Biome-BGC v4.2 (Golinkoff 2010, pp. 48–49).
//!
//! **Limits:** All organ stocks are tracked in `mol C`; tissue fractions, maintenance rates, and
//! construction yields are caller-declared inputs.
use super::*;

pub const DAILY_ALLOCATION: &str = "daily-net-allocation";
pub const ORGAN_MODEL: &str = "organ-allocation";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Split {
    leaf_fraction: f64,
    root_fraction: f64,
}

impl Split {
    fn valid(&self) -> bool {
        (0.0..=1.).contains(&self.leaf_fraction)
            && (0.0..=1.).contains(&self.root_fraction)
            && self.leaf_fraction + self.root_fraction <= 1.
    }
    fn fractions(&self, amount: f64) -> (f64, f64, f64) {
        let leaf = self.leaf_fraction * amount;
        let root = (self.root_fraction * amount).min(amount - leaf);
        (leaf, amount - leaf - root, root)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Allocation {
    pub(super) timing: Option<String>,
    initial: Split,
    growth: Split,
    leaf_m2_per_mol_leaf_c: f64,
    one_sided_leaf_m2_per_crown_m2: f64,
    wood_maintenance_per_day: f64,
    root_maintenance_per_day: f64,
    construction_yield: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct OrganPools {
    pub leaf_mol_c: f64,
    pub wood_mol_c: f64,
    pub root_mol_c: f64,
    pub(super) initial_wood_mol_c: f64,
    pub foliated_crown_projection_m2: f64,
    pub paid_maintenance_mol_c: f64,
    pub construction_respiration_mol_c: f64,
    pub shed_to_litter_mol_c: f64,
    pub reserve_spent_on_flush_mol_c: f64,
}

impl Allocation {
    pub(super) fn validate(&self, step_seconds: i64) -> Result<()> {
        if let Some(timing) = &self.timing {
            if timing != DAILY_ALLOCATION {
                return Err(Error::Unsupported);
            }
            if step_seconds <= 0 || 86400 % step_seconds != 0 {
                return Err(Error::Invalid(
                    "daily allocation requires a step dividing 86400 seconds",
                ));
            }
        }
        if !self.initial.valid()
            || !self.growth.valid()
            || self.initial.leaf_fraction + self.initial.root_fraction >= 1.
            || !positive(self.leaf_m2_per_mol_leaf_c)
            || !positive(self.one_sided_leaf_m2_per_crown_m2)
            || ![self.wood_maintenance_per_day, self.root_maintenance_per_day]
                .iter()
                .all(|r| r.is_finite() && *r >= 0.)
            || !positive(self.construction_yield)
            || self.construction_yield > 1.
        {
            return Err(Error::Invalid("organ allocation parameters"));
        }
        Ok(())
    }
    pub(super) fn initialize(&self, amount: f64) -> Result<OrganPools> {
        let (leaf, wood, root) = self.initial.fractions(amount);
        if self.initial.leaf_fraction > 0. && leaf == 0. {
            return Err(Error::Invalid("initial organ carbon"));
        }
        OrganPools::from_amounts(leaf, wood, root)
    }
    pub(super) fn woody_root_demand(&self, p: &OrganPools, seconds: i64) -> f64 {
        (p.wood_mol_c * self.wood_maintenance_per_day
            + p.root_mol_c * self.root_maintenance_per_day)
            * (seconds as f64 / 86400.)
    }

    /// Pipe-model sapwood-only and Q10-scaled maintenance respiration (`water-energy-physiology`).
    ///
    /// Living sapwood carbon is bounded by `sapwood_factor * leaf_area_m2 * height_m`
    /// (Shinozaki et al. 1964; Mencuccini et al. 2019), so dead heartwood does not respire.
    pub(super) fn woody_root_demand_scaled(
        &self,
        p: &OrganPools,
        leaf_area_m2: f64,
        height_m: f64,
        sapwood_factor: f64,
        resp_temp_factor: f64,
        seconds: i64,
    ) -> f64 {
        let living_wood = if sapwood_factor > 0. {
            p.wood_mol_c
                .min(sapwood_factor * leaf_area_m2.max(0.) * height_m.max(0.))
        } else {
            p.wood_mol_c
        };
        (living_wood * self.wood_maintenance_per_day + p.root_mol_c * self.root_maintenance_per_day)
            * resp_temp_factor
            * (seconds as f64 / 86400.)
    }
    pub(super) fn grow(&self, p: &mut OrganPools, spend: f64) -> f64 {
        let built = spend * self.construction_yield;
        let (leaf, wood, root) = self.growth.fractions(built);
        p.leaf_mol_c += leaf;
        p.wood_mol_c += wood;
        p.root_mol_c += root;
        p.construction_respiration_mol_c += spend - built;
        spend - built
    }
    pub(super) fn flush(&self, p: &mut OrganPools, spend: f64) -> (f64, f64) {
        let built = spend * self.construction_yield;
        p.leaf_mol_c += built;
        p.reserve_spent_on_flush_mol_c += spend;
        p.construction_respiration_mol_c += spend - built;
        (built, spend - built)
    }

    pub(super) fn leaf_m2_per_mol_leaf_c(&self) -> f64 {
        self.leaf_m2_per_mol_leaf_c
    }
    pub(super) fn construction_yield(&self) -> f64 {
        self.construction_yield
    }

    pub(super) fn dimensions(&self, p: &mut Plant, height_m: f64) -> Result<()> {
        p.height_m = height_m;
        let o = p
            .organs
            .as_mut()
            .ok_or(Error::Invalid("missing organ pools"))?;
        p.structural_mol_c = o.total();
        p.leaf_area_m2 = o.leaf_mol_c
            * p.profile_leaf_m2_per_mol_c
                .unwrap_or(self.leaf_m2_per_mol_leaf_c);
        o.foliated_crown_projection_m2 = p.leaf_area_m2 / self.one_sided_leaf_m2_per_crown_m2;
        if ![
            o.leaf_mol_c,
            o.wood_mol_c,
            o.root_mol_c,
            o.foliated_crown_projection_m2,
            p.structural_mol_c,
            p.height_m,
            p.leaf_area_m2,
            o.paid_maintenance_mol_c,
            o.construction_respiration_mol_c,
            o.shed_to_litter_mol_c,
            o.reserve_spent_on_flush_mol_c,
        ]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.)
        {
            return Err(Error::Invalid("organ state outside numeric range"));
        }
        Ok(())
    }
}
impl OrganPools {
    pub(super) fn from_amounts(leaf: f64, wood: f64, root: f64) -> Result<Self> {
        if !positive(wood) || !root.is_finite() || root < 0. || !leaf.is_finite() || leaf < 0. {
            return Err(Error::Invalid("invalid initial structural carbon pools"));
        }
        Ok(OrganPools {
            leaf_mol_c: leaf,
            wood_mol_c: wood,
            root_mol_c: root,
            initial_wood_mol_c: wood,
            foliated_crown_projection_m2: 0.,
            paid_maintenance_mol_c: 0.,
            construction_respiration_mol_c: 0.,
            shed_to_litter_mol_c: 0.,
            reserve_spent_on_flush_mol_c: 0.,
        })
    }
    pub(super) fn total(&self) -> f64 {
        self.wood_mol_c + self.leaf_mol_c + self.root_mol_c
    }
    pub(super) fn prune(&mut self, fraction: f64) -> f64 {
        let leaf = self.leaf_mol_c * fraction;
        let wood = self.wood_mol_c * fraction;
        self.leaf_mol_c -= leaf;
        self.wood_mol_c -= wood;
        leaf + wood
    }
}

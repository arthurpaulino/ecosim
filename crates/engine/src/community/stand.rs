//! Exchangeable stems sharing size, exposure and extensive resource accounts.
use super::*;
pub const STAND_MODEL: &str = "stand-size-class";

/// Counts and extensive live stocks in a half-open interval of representative stem height.
#[derive(Debug, Default, Serialize)]
pub struct HeightBand {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub psii: Option<PsiiSummary>,
    pub lower_m: f64,
    pub upper_m: Option<f64>,
    pub records: usize,
    pub stems: u64,
    pub minimum_height_m: Option<f64>,
    pub maximum_height_m: Option<f64>,
    pub minimum_reserve_mol_c_per_stem: Option<f64>,
    pub maximum_reserve_mol_c_per_stem: Option<f64>,
    pub leaf_area_m2: f64,
    pub structural_mol_c: f64,
    pub reserve_mol_c: f64,
}

/// Includes only represented stems with a living leaf and an assigned activity profile.
#[derive(Debug, Serialize)]
pub struct PsiiSummary {
    pub stems: u64,
    pub leaf_area_m2: f64,
    pub mean_by_leaf_area: f64,
    pub minimum: f64,
    pub maximum: f64,
}

/// Cumulative counts reconstructed from the opening inventory and committed events.
#[derive(Clone, Debug, Default, Serialize)]
pub(super) struct StemFlows {
    pub opening: u64,
    pub transplanted: u64,
    pub naturally_recruited: u64,
    pub census_deaths: u64,
    pub removed_off_site: u64,
    pub removed_on_site: u64,
    pub felled_for_recovery: u64,
}

impl StemFlows {
    pub(super) fn closes(&self, living: u64, established: u64) -> bool {
        self.opening + self.transplanted + established
            == living
                + self.census_deaths
                + self.removed_off_site
                + self.removed_on_site
                + self.felled_for_recovery
            && self.naturally_recruited <= established
    }
}

impl State {
    /// Each class contributes its stem count at its representative height and its stocks once.
    pub fn height_bands(&self, edges: &[crate::Metres]) -> Result<Vec<HeightBand>> {
        self.count_height_bands(edges, None)
    }

    /// Include the full count and stocks of stems rooted at representative positions in the
    /// rectangle. Adjacent rectangles share no stems, even on their common boundary.
    pub fn height_bands_within(
        &self,
        edges: &[crate::Metres],
        grid: &crate::Grid,
        bounds: PlotRect,
    ) -> Result<Vec<HeightBand>> {
        if !bounds.within_plot(grid) {
            return Err(Error::Invalid(
                "stand bounds must enclose a positive area within the plot",
            ));
        }
        self.count_height_bands(edges, Some(bounds))
    }

    fn count_height_bands(
        &self,
        edges: &[crate::Metres],
        bounds: Option<PlotRect>,
    ) -> Result<Vec<HeightBand>> {
        let mut lower_m = 0.;
        let mut bands = Vec::with_capacity(edges.len() + 1);
        for edge in edges {
            if !edge.0.is_finite() || edge.0 <= lower_m {
                return Err(Error::Invalid(
                    "height band edges must be positive and increasing",
                ));
            }
            bands.push(HeightBand {
                lower_m,
                upper_m: Some(edge.0),
                ..Default::default()
            });
            lower_m = edge.0;
        }
        bands.push(HeightBand {
            lower_m,
            ..Default::default()
        });
        for p in &self.plants {
            if bounds.is_some_and(|b| !b.contains(p.east_m, p.north_m)) {
                continue;
            }
            let band = &mut bands[edges.partition_point(|edge| edge.0 <= p.height_m)];
            band.records += 1;
            band.stems += u64::from(p.stems());
            band.minimum_height_m =
                Some(band.minimum_height_m.unwrap_or(p.height_m).min(p.height_m));
            band.maximum_height_m =
                Some(band.maximum_height_m.unwrap_or(p.height_m).max(p.height_m));
            let reserve = p.reserve_mol_c / f64::from(p.stems());
            band.minimum_reserve_mol_c_per_stem = Some(
                band.minimum_reserve_mol_c_per_stem
                    .unwrap_or(reserve)
                    .min(reserve),
            );
            band.maximum_reserve_mol_c_per_stem = Some(
                band.maximum_reserve_mol_c_per_stem
                    .unwrap_or(reserve)
                    .max(reserve),
            );
            if let Some(f) = p.psii.as_ref().and_then(|leaf| leaf.functional_fraction) {
                let summary = band.psii.get_or_insert(PsiiSummary {
                    stems: 0,
                    leaf_area_m2: 0.,
                    mean_by_leaf_area: f,
                    minimum: f,
                    maximum: f,
                });
                // Class leaf area is already extensive across its stems.
                summary.stems += u64::from(p.stems());
                summary.leaf_area_m2 += p.leaf_area_m2;
                summary.mean_by_leaf_area +=
                    (f - summary.mean_by_leaf_area) * (p.leaf_area_m2 / summary.leaf_area_m2);
                summary.minimum = summary.minimum.min(f);
                summary.maximum = summary.maximum.max(f);
            }
            band.leaf_area_m2 += p.leaf_area_m2;
            band.structural_mol_c += p.structural_mol_c;
            band.reserve_mol_c += p.reserve_mol_c;
            if !band.leaf_area_m2.is_finite()
                || !band.structural_mol_c.is_finite()
                || !band.reserve_mol_c.is_finite()
            {
                return Err(Error::Invalid("height band stock overflow"));
            }
        }
        Ok(bands)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SizeClass {
    model: String,
    pub stems: u32,
    pub taxon: String,
    pub established_at: Option<Tick>,
    stock_basis: Basis,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) foliage_patch: Option<Box<footprint::Rect>>,
    /// Current woody area per unit of prescribed ground area.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub woody_area_index: Option<f64>,
    pub provenance: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Basis {
    ClassTotal,
}
impl SizeClass {
    pub(super) fn opening(
        taxon: String,
        established_at: Option<Tick>,
        stems: u32,
        provenance: String,
    ) -> Self {
        Self {
            model: STAND_MODEL.into(),
            stems,
            taxon,
            established_at,
            stock_basis: Basis::ClassTotal,
            foliage_patch: None,
            woody_area_index: None,
            provenance,
        }
    }
    /// Ground area across which the class distributes foliage, if explicitly prescribed.
    pub fn foliage_patch_area_m2(&self) -> Option<f64> {
        self.foliage_patch.as_ref().map(|patch| patch.area())
    }

    pub(super) fn validate(
        &self,
        planting: &Planting,
        scenario: &Scenario,
        at: Tick,
        grid: &crate::Grid,
    ) -> Result<()> {
        if let Some(patch) = &self.foliage_patch
            && (scenario.crown_light.is_none()
                || !patch.within_plot(grid)
                || !patch.contains(planting.east_m, planting.north_m))
        {
            return Err(Error::Invalid(
                "a foliage patch needs crown light and an on-plot rectangle containing its representative stem",
            ));
        }
        let plant = planting.id;
        if let Some(wai) = self.woody_area_index
            && (wai < 0.
                || !wai.is_finite()
                || !self
                    .foliage_patch_area_m2()
                    .is_some_and(|area| (wai * area).is_finite()))
        {
            return Err(Error::Invalid(
                "woody area index requires a finite nonnegative area on a foliage patch",
            ));
        }
        if self.model != STAND_MODEL
            || self.stems == 0
            || self.taxon.trim().is_empty()
            || self.provenance.trim().is_empty()
            || self.established_at.is_some_and(|date| date > at)
            || scenario
                .pollination
                .as_ref()
                .is_some_and(|p| p.names_plant(plant))
            || scenario
                .demography
                .as_ref()
                .is_some_and(|d| d.requires_individual_mother(plant))
        {
            return Err(Error::Invalid(
                "stand size class count, age, provenance or individual parentage",
            ));
        }
        Ok(())
    }
}
impl Planting {
    /// A single representative planting from a template whose inputs may be class totals.
    pub fn one_stem(&self) -> Result<Self> {
        let mut p = self.clone();
        if let Some(c) = &mut p.cohort {
            if c.stems == 0 {
                return Err(Error::Invalid("empty planting class"));
            }
            p.structural_mol_c /= f64::from(c.stems);
            p.reserve_mol_c /= f64::from(c.stems);
            c.stems = 1;
            c.foliage_patch = None;
            c.woody_area_index = None;
        }
        Ok(p)
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct ClassSurvival {
    pub class: PlantId,
    pub opening: u32,
    pub surviving: u32,
}
/// Unbiased rounding of a grouped expectation. For one stem this is the individual draw.
pub(super) fn surviving(
    stems: u32,
    probability: f64,
    seed: u64,
    census: u32,
    id: PlantId,
    at: Tick,
) -> Result<u32> {
    let expected = f64::from(stems) * probability;
    let whole = expected.floor() as u32;
    Ok(whole + u32::from(census_survivor(expected.fract(), seed, census, id, at)?))
}
/// Carbon stocks used by the current geometric height rule, at this record's stem count.
#[derive(Debug, Serialize)]
pub struct HeightBasis {
    pub pool: &'static str,
    pub reference_height_m: f64,
    pub reference_mol_c: f64,
    pub current_mol_c: f64,
}
impl HeightBasis {
    pub(super) fn scaled_height(&self) -> f64 {
        self.reference_height_m * (self.current_mol_c / self.reference_mol_c).cbrt()
    }
}
impl Plant {
    pub fn height_basis(&self) -> HeightBasis {
        let (pool, reference_mol_c, current_mol_c) = match &self.organs {
            Some(parts) => ("wood", parts.initial_wood_mol_c, parts.wood_mol_c),
            None => (
                "structural",
                self.initial_structural_mol_c,
                self.structural_mol_c,
            ),
        };
        HeightBasis {
            pool,
            reference_height_m: self.initial_height_m,
            reference_mol_c,
            current_mol_c,
        }
    }
    pub fn stems(&self) -> u32 {
        self.cohort.as_ref().map_or(1, |c| c.stems)
    }
    /// Withdraw exchangeable stems while retaining per-stem size and cumulative class fluxes.
    pub(super) fn withdraw_stems(&mut self, stems: u32) -> Result<RemovedStocks> {
        let count = self.stems();
        if stems == 0 || stems > count {
            return Err(Error::Invalid("stem removal exceeds live count or is zero"));
        }
        let remaining = count - stems;
        let fraction = f64::from(remaining) / f64::from(count);
        let take = |value: &mut f64| {
            let before = *value;
            *value *= fraction;
            before - *value
        };
        let mut removed = RemovedStocks {
            reserve_mol_c: take(&mut self.reserve_mol_c),
            mg_n: (u128::from(self.tracked_mg_n) * u128::from(stems) / u128::from(count)) as u64,
            ..Default::default()
        };
        if let Some(o) = &mut self.organs {
            removed.partitioned = true;
            removed.wood_mol_c = take(&mut o.wood_mol_c);
            removed.roots_mol_c = take(&mut o.root_mol_c);
            removed.leaf_mol_c = take(&mut o.leaf_mol_c);
            self.structural_mol_c = o.total();
            o.initial_wood_mol_c *= fraction;
        } else {
            removed.unpartitioned_mol_c = take(&mut self.structural_mol_c);
        }
        self.tracked_mg_n -= removed.mg_n;
        self.initial_structural_mol_c *= fraction;
        if let Some(net) = &mut self.daily_net_before_construction_mol_c {
            *net *= fraction;
        }
        if let Some(c) = &mut self.cohort {
            c.stems = remaining;
            if let Some(wai) = &mut c.woody_area_index {
                *wai *= fraction;
            }
        }
        Ok(removed)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StemFate {
    ExportWholePlants,
    LeaveOnSite,
    RecoverTissues(RecoveryShares),
}

/// Shares of the felled wood C, leaf C and tracked N that cross the site boundary.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryShares {
    pub parts: u32,
    pub wood: u32,
    pub leaf: u32,
    pub tracked_n: u32,
}

impl RecoveryShares {
    pub(super) fn valid(self) -> bool {
        self.parts > 0
            && [self.wood, self.leaf, self.tracked_n]
                .iter()
                .all(|v| *v <= self.parts)
            && (self.wood > 0 || self.leaf > 0 || self.tracked_n == 0)
    }

    /// Apply declared shares to the aboveground organ C and tracked N of the felled stock.
    pub fn exported(
        self,
        wood_mol_c: f64,
        leaf_mol_c: f64,
        mg_n: u64,
    ) -> Result<RecoveredMaterial> {
        if !self.valid()
            || ![wood_mol_c, leaf_mol_c]
                .iter()
                .all(|v| v.is_finite() && *v >= 0.)
        {
            return Err(Error::Invalid(
                "invalid tissue recovery shares or carbon stocks",
            ));
        }
        let share = |parts| f64::from(parts) / f64::from(self.parts);
        let wood_mol_c = wood_mol_c * share(self.wood);
        let leaf_mol_c = leaf_mol_c * share(self.leaf);
        let mg_n = if wood_mol_c == 0. && leaf_mol_c == 0. {
            0
        } else {
            (u128::from(mg_n) * u128::from(self.tracked_n) / u128::from(self.parts)) as u64
        };
        Ok(RecoveredMaterial {
            wood_mol_c,
            leaf_mol_c,
            mg_n,
        })
    }
}

/// Wood C, leaf C and tracked N exported by selective recovery.
#[derive(Clone, Default, Debug, Serialize)]
pub struct RecoveredMaterial {
    pub wood_mol_c: f64,
    pub leaf_mol_c: f64,
    pub mg_n: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct TissueRecovery {
    pub exported_wood_mol_c: f64,
    pub exported_leaf_mol_c: f64,
    pub exported_mg_n: u64,
    pub retained_wood_mol_c: f64,
    pub retained_leaf_mol_c: f64,
    pub retained_roots_mol_c: f64,
    pub retained_reserve_mol_c: f64,
    pub retained_mg_n: u64,
}

impl StemFate {
    pub(super) fn validate(self, partitioned: bool) -> Result<()> {
        if let Self::RecoverTissues(shares) = self
            && (!partitioned || !shares.valid())
        {
            return Err(Error::Invalid(
                "tissue recovery requires organ stocks and valid export shares",
            ));
        }
        Ok(())
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::ExportWholePlants => "export_whole_plants",
            Self::LeaveOnSite => "leave_on_site",
            Self::RecoverTissues(_) => "recover_tissues",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct StemRemoval {
    pub sequence: u32,
    pub plant: PlantId,
    pub opening: u32,
    pub removed: u32,
    pub fate: StemFate,
    pub moved_mol_c: f64,
    pub moved_mg_n: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery: Option<TissueRecovery>,
}

#[derive(Default)]
pub(super) struct RemovedStocks {
    partitioned: bool,
    wood_mol_c: f64,
    roots_mol_c: f64,
    leaf_mol_c: f64,
    reserve_mol_c: f64,
    unpartitioned_mol_c: f64,
    pub mg_n: u64,
}

impl RemovedStocks {
    pub fn carbon(&self) -> f64 {
        self.wood_mol_c
            + self.leaf_mol_c
            + self.roots_mol_c
            + self.unpartitioned_mol_c
            + self.reserve_mol_c
    }
    /// Split the withdrawn stocks before depositing the remainder on the original footprint.
    pub fn recover(&mut self, shares: RecoveryShares) -> Result<TissueRecovery> {
        if !self.partitioned {
            return Err(Error::Invalid("tissue recovery needs organ stocks"));
        }
        let recovered = shares.exported(self.wood_mol_c, self.leaf_mol_c, self.mg_n)?;
        self.wood_mol_c -= recovered.wood_mol_c;
        self.leaf_mol_c -= recovered.leaf_mol_c;
        self.mg_n -= recovered.mg_n;
        Ok(TissueRecovery {
            exported_wood_mol_c: recovered.wood_mol_c,
            exported_leaf_mol_c: recovered.leaf_mol_c,
            exported_mg_n: recovered.mg_n,
            retained_wood_mol_c: self.wood_mol_c,
            retained_leaf_mol_c: self.leaf_mol_c,
            retained_roots_mol_c: self.roots_mol_c,
            retained_reserve_mol_c: self.reserve_mol_c,
            retained_mg_n: self.mg_n,
        })
    }
    pub fn deposit(&self, pool: &mut SurfacePools) {
        if self.partitioned {
            let dead = pool.dead_tissues.get_or_insert_with(DeadTissues::default);
            dead.wood_mol_c += self.wood_mol_c;
            dead.roots_mol_c += self.roots_mol_c;
            pool.leaf_litter
                .get_or_insert_with(LeafLitter::default)
                .remaining_mol_c += self.leaf_mol_c;
        }
        pool.residue_mol_c += self.reserve_mol_c + self.unpartitioned_mol_c;
        pool.residue_mg_n += self.mg_n;
    }
}

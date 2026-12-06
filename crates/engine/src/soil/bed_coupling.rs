//! Pre-decision physical coupling tiers, overlap warnings and regret checks
//! for bed-to-district watering comparisons.
use super::*;
use std::collections::BTreeSet;

pub const BED_COUPLING_FORMAT: &str = "bed-coupling";

/// What a Tier 3 label means. It describes supports at one instant and makes no claim about
/// any later time: growth, phenology, demography and scheduled events can all move supports.
pub const TIER3_CLASSIFICATION: &str = concat!(
    "At the reported time, Tier 3 roots have no access to soil stores used by bed plants ",
    "or covered by the beds' specified irrigation areas. They can share other stores with Tier 1 neighbours. ",
    "The light checks found no shared canopy cell where a Tier 3 plant could reduce light for a bed plant ",
    "or one of its Tier 1 root competitors. Reclassify at each watering decision. ",
    "Oblique tree-to-tree shade and lateral soil flow are unmodelled."
);

/// Which crowns the optional solar-ray screen tests.
pub const OPENING_STATE_CROWNS: &str = "opening_state";

pub const FIXED_ROOT_SHARE_NOTE: &str = "Root-zone uptake shares are fixed (no compensatory shift toward wet soil); trees rooted partly outside the watered footprint can satisfy at most their inside-footprint share of demand from the dose, which can favour beds rooted wholly inside the footprint. No field data here tests this effect.";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BedWateringTarget {
    pub name: String,
    pub bounds: PlotRect,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub irrigation_area: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CouplingTier {
    DecisionBed,
    Tier1,
    Tier2,
    Tier3,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlantCoupling {
    pub plant_id: PlantId,
    pub stems: u32,
    pub is_cohort: bool,
    pub tier: CouplingTier,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bed_name: Option<String>,
    pub shared_root_stores: usize,
    pub shared_root_weight: f64,
    pub root_priority_score: f64,
    pub overtopping_bed_pixels: usize,
    pub overtopping_bed_area_m2: f64,
    pub optical_priority_score: f64,
    pub overtopping_tier1_root_pixels: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inside_irrigation_root_share: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CohortOverlapWarning {
    pub plant_id: PlantId,
    pub stems: u32,
    pub tier: CouplingTier,
    pub shared_root_stores: usize,
    pub overtopping_bed_pixels: usize,
    pub overtopping_tier1_root_pixels: usize,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ObliqueSunPathFlag {
    pub bed_name: String,
    pub tier3_plant_id: PlantId,
    pub stems: u32,
    pub is_cohort: bool,
    pub crossing_seconds: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crossing_beam_mol_m2: Option<f64>,
}

/// The interval over which direct solar rays to each bed were screened. The rays are tested
/// against the crown planes of the state at `at_utc_s`; crowns are not advanced through it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct SunPathScreen {
    pub start_utc_s: Tick,
    pub end_utc_s: Tick,
    pub sample_seconds: i64,
    pub crown_supports: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct BedCouplingSummary {
    pub name: String,
    pub bounds: PlotRect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub irrigation_area: Option<u32>,
    pub decision_records: usize,
    pub decision_stems: u64,
    pub decision_cohorts: usize,
    pub root_stores: usize,
    pub optical_pixels: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coarsest_optical_width_m: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_inside_irrigation_root_share: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mean_inside_irrigation_root_share: Option<f64>,
    pub partial_root_footprint_warning: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct BedCouplingReport {
    pub format: &'static str,
    /// The instant whose state supplied every soil and optical support used for the tiers.
    pub at_utc_s: Tick,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sun_path_screen: Option<SunPathScreen>,
    pub allocation_timing: &'static str,
    pub optical_model: &'static str,
    pub soil_model: &'static str,
    pub scenario_sha256: String,
    pub manifest_sha256: String,
    pub state_sha256: String,
    pub report_code_sha256: String,
    pub decision_bed_records: usize,
    pub tier1_records: usize,
    pub tier2_records: usize,
    pub tier3_records: usize,
    pub tier1_cohorts: usize,
    pub tier2_cohorts: usize,
    pub tier3_cohorts: usize,
    pub tier3_classification: &'static str,
    pub unmodelled_processes: Vec<&'static str>,
    pub fixed_root_share_note: &'static str,
    pub grid_coarseness_warning: bool,
    pub beds: Vec<BedCouplingSummary>,
    pub plants: Vec<PlantCoupling>,
    pub cohort_overlap_warnings: Vec<CohortOverlapWarning>,
    pub oblique_sun_path_checked: bool,
    pub tier3_oblique_sun_path_flags: Vec<ObliqueSunPathFlag>,
}

/// Decision regret evaluated on the individual-tree reference uptake gain.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct WateringRegret {
    pub dose_m3: f64,
    pub reference_best_uptake_m3: f64,
    pub reference_chosen_uptake_m3: f64,
    pub regret_m3: f64,
    pub regret_fraction_of_dose: f64,
    pub regret_fraction_of_best_uptake: f64,
    pub threshold_m3: f64,
    pub exceeds_threshold: bool,
}

impl WateringRegret {
    /// Evaluate `R = ΔU_best − ΔU_chosen` against `max(0.02 · D, 0.10 · ΔU_best)`.
    pub fn evaluate(
        dose_m3: f64,
        reference_best_uptake_m3: f64,
        reference_chosen_uptake_m3: f64,
    ) -> Result<Self> {
        if !positive(dose_m3)
            || !reference_best_uptake_m3.is_finite()
            || !reference_chosen_uptake_m3.is_finite()
            || reference_best_uptake_m3 < 0.
            || reference_chosen_uptake_m3 < 0.
            || reference_chosen_uptake_m3 > reference_best_uptake_m3 + 1e-12
        {
            return Err(Error::Invalid("watering regret inputs"));
        }
        let regret_m3 = (reference_best_uptake_m3 - reference_chosen_uptake_m3).max(0.);
        let threshold_m3 = (0.02 * dose_m3).max(0.10 * reference_best_uptake_m3);
        let regret_fraction_of_dose = regret_m3 / dose_m3;
        let regret_fraction_of_best_uptake = if reference_best_uptake_m3 > 0. {
            regret_m3 / reference_best_uptake_m3
        } else {
            0.
        };
        Ok(Self {
            dose_m3,
            reference_best_uptake_m3,
            reference_chosen_uptake_m3,
            regret_m3,
            regret_fraction_of_dose,
            regret_fraction_of_best_uptake,
            threshold_m3,
            exceeds_threshold: regret_m3 > threshold_m3,
        })
    }
}

fn union_rect(a: Option<PlotRect>, b: PlotRect) -> Option<PlotRect> {
    Some(match a {
        Some(r) => PlotRect {
            west_m: r.west_m.min(b.west_m),
            east_m: r.east_m.max(b.east_m),
            south_m: r.south_m.min(b.south_m),
            north_m: r.north_m.max(b.north_m),
        },
        None => b,
    })
}

impl Run {
    fn plant_soil_stores(&self, plant: &Plant) -> Vec<(usize, f64)> {
        if let (Some(mesh), Some(zone)) = (&self.world.mesh, plant.root_zone) {
            return mesh.root_stores(zone).to_vec();
        }
        if plant.root_access.is_empty() {
            return vec![(plant.cell.0 as usize, 1.)];
        }
        let total: f64 = plant.root_access.iter().map(|r| f64::from(r.parts)).sum();
        plant
            .root_access
            .iter()
            .map(|r| (r.store as usize, f64::from(r.parts) / total))
            .collect()
    }

    fn inside_irrigation_root_share(
        &self,
        plant: &Plant,
        bed: &BedWateringTarget,
        irrigation_cols: Option<&BTreeSet<usize>>,
    ) -> f64 {
        let stores = self.plant_soil_stores(plant);
        if let Some(mesh) = &self.world.mesh {
            let stride = mesh.column_stride();
            let sum: f64 = stores
                .iter()
                .map(|&(store, weight)| {
                    let col = store % stride;
                    if let Some(cols) = irrigation_cols {
                        if cols.contains(&col) { weight } else { 0. }
                    } else {
                        let rect = mesh.axes.bounds(col);
                        rect.intersection(bed.bounds)
                            .map_or(0., |part| weight * (part.area() / rect.area()))
                    }
                })
                .sum();
            return sum.clamp(0., 1.);
        }
        let grid = self.garden().grid();
        let width = grid.width_m.0;
        let cell_area = width * width;
        let cell_count = self.world.cell_count;
        let sum: f64 = stores
            .iter()
            .map(|&(store, weight)| {
                let cell = (store % cell_count) as u32;
                let col = cell % grid.columns;
                let row = cell / grid.columns;
                let rect = PlotRect {
                    west_m: f64::from(col) * width,
                    east_m: f64::from(col + 1) * width,
                    south_m: f64::from(row) * width,
                    north_m: f64::from(row + 1) * width,
                };
                rect.intersection(bed.bounds)
                    .map_or(0., |part| weight * (part.area() / cell_area))
            })
            .sum();
        sum.clamp(0., 1.)
    }

    /// Classify living records by physical coupling to named decision beds, using the
    /// actual (including pooled cohort) soil and optical supports of the current state.
    /// The tiers describe that instant and are not a forecast. `window_end` optionally
    /// screens each bed's direct solar rays from the cursor to that time against the
    /// current Tier 3 crown planes; the crowns are not advanced through the interval.
    pub fn bed_coupling(
        &self,
        beds: &[BedWateringTarget],
        window_end: Option<Tick>,
        max_sample_seconds: Option<i64>,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<BedCouplingReport> {
        let grid = self.garden().grid();
        if beds.is_empty() {
            return Err(Error::Invalid("bed coupling requires at least one bed"));
        }
        let mut names = BTreeSet::new();
        for (i, bed) in beds.iter().enumerate() {
            if bed.name.trim().is_empty() || !names.insert(bed.name.as_str()) {
                return Err(Error::Invalid("unique non-empty bed names required"));
            }
            if !bed.bounds.within_plot(grid) {
                return Err(Error::Invalid("decision bed outside plot or empty"));
            }
            if beds[..i]
                .iter()
                .any(|other| bed.bounds.intersection(other.bounds).is_some())
            {
                return Err(Error::Invalid("decision beds must not overlap"));
            }
            if let Some(area) = bed.irrigation_area {
                let Some(mesh) = &self.world.mesh else {
                    return Err(Error::Invalid(
                        "irrigation area requires physical root zones",
                    ));
                };
                if mesh.irrigation_targets(area).is_none() {
                    return Err(Error::Invalid("unknown irrigation area for decision bed"));
                }
            }
        }

        let state = self.state();
        let plants = &state.plants;
        let mut bed_of_plant: Vec<Option<usize>> = vec![None; plants.len()];
        let mut bed_soil_stores = BTreeSet::new();
        let mut per_bed_stores: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); beds.len()];
        let mut per_bed_irrigation_cols: Vec<Option<BTreeSet<usize>>> =
            Vec::with_capacity(beds.len());

        for (bed_idx, bed) in beds.iter().enumerate() {
            let cols = if let (Some(mesh), Some(area)) = (&self.world.mesh, bed.irrigation_area) {
                let targets = mesh.irrigation_targets(area).expect("validated above");
                let stride = mesh.column_stride();
                let slabs = mesh.slab_count();
                let mut set = BTreeSet::new();
                for &(col, _) in targets {
                    set.insert(col);
                    for slab in 0..slabs {
                        let store = slab * stride + col;
                        bed_soil_stores.insert(store);
                        per_bed_stores[bed_idx].insert(store);
                    }
                }
                Some(set)
            } else {
                None
            };
            per_bed_irrigation_cols.push(cols);
        }

        let mut inside_shares: Vec<Option<f64>> = vec![None; plants.len()];
        for (idx, p) in plants.iter().enumerate() {
            if let Some(bed_idx) = beds
                .iter()
                .position(|b| b.bounds.contains(p.east_m, p.north_m))
            {
                bed_of_plant[idx] = Some(bed_idx);
                for (store, _) in self.plant_soil_stores(p) {
                    bed_soil_stores.insert(store);
                    per_bed_stores[bed_idx].insert(store);
                }
                inside_shares[idx] = Some(self.inside_irrigation_root_share(
                    p,
                    &beds[bed_idx],
                    per_bed_irrigation_cols[bed_idx].as_ref(),
                ));
            }
        }

        // Direct root coupling for every non-bed plant.
        let mut shared_root_stores = vec![0usize; plants.len()];
        let mut shared_root_weight = vec![0.0f64; plants.len()];
        let mut root_priority_score = vec![0.0f64; plants.len()];
        for (idx, p) in plants.iter().enumerate() {
            if bed_of_plant[idx].is_some() {
                continue;
            }
            let mut count = 0usize;
            let mut weight = 0.0f64;
            for (store, w) in self.plant_soil_stores(p) {
                if bed_soil_stores.contains(&store) {
                    count += 1;
                    weight += w;
                }
            }
            shared_root_stores[idx] = count;
            shared_root_weight[idx] = weight;
            root_priority_score[idx] = weight * p.leaf_area_m2;
        }

        // Optical coupling on actual (including pooled cohort) supports.
        let mut overtopping_bed_pixels = vec![0usize; plants.len()];
        let mut overtopping_bed_area_m2 = vec![0.0f64; plants.len()];
        let mut optical_priority_score = vec![0.0f64; plants.len()];
        let mut overtopping_tier1_root_pixels = vec![0usize; plants.len()];
        let mut per_bed_optical_pixels: Vec<BTreeSet<(u32, u32, u32)>> =
            vec![BTreeSet::new(); beds.len()];
        let mut per_bed_coarsest_optical: Vec<Option<f64>> = vec![None; beds.len()];

        let crown_footprints = if let Some(crown) = &self.world.scenario.crown_light {
            let (footprints, _) = crown.footprints(plants)?;
            let mut bed_pixels: BTreeMap<(u32, u32, u32), (PlotRect, f64)> = BTreeMap::new();
            let mut bed_bbox: Option<PlotRect> = None;

            for f in &footprints {
                if let Some(bed_idx) = bed_of_plant[f.plant] {
                    crown.visit_footprint_pixels(f, |key, pixel, _, width| {
                        per_bed_optical_pixels[bed_idx].insert(key);
                        per_bed_coarsest_optical[bed_idx] =
                            Some(per_bed_coarsest_optical[bed_idx].map_or(width, |w| w.max(width)));
                        bed_bbox = union_rect(bed_bbox, pixel);
                        bed_pixels
                            .entry(key)
                            .and_modify(|entry| entry.1 = entry.1.min(f.up_m))
                            .or_insert((pixel, f.up_m));
                    });
                }
            }

            if let Some(bbox) = bed_bbox {
                for f in &footprints {
                    if bed_of_plant[f.plant].is_some() || f.rect.intersection(bbox).is_none() {
                        continue;
                    }
                    let density = f.leaf_m2 / f.inside_m2 + f.woody_index;
                    for &(pixel, min_bed_up) in bed_pixels.values() {
                        if f.up_m >= min_bed_up
                            && let Some(ov) = f.rect.intersection(pixel)
                        {
                            overtopping_bed_pixels[f.plant] += 1;
                            overtopping_bed_area_m2[f.plant] += ov.area();
                            optical_priority_score[f.plant] += ov.area() * density;
                        }
                    }
                }
            }

            // Tier 2: crowns overtopping or co-level with a Tier 1 root competitor.
            let mut t1_root_pixels: BTreeMap<(u32, u32, u32), (PlotRect, f64)> = BTreeMap::new();
            let mut t1_bbox: Option<PlotRect> = None;
            for f in &footprints {
                if bed_of_plant[f.plant].is_none() && shared_root_stores[f.plant] > 0 {
                    crown.visit_footprint_pixels(f, |key, pixel, _, _| {
                        t1_bbox = union_rect(t1_bbox, pixel);
                        t1_root_pixels
                            .entry(key)
                            .and_modify(|entry| entry.1 = entry.1.min(f.up_m))
                            .or_insert((pixel, f.up_m));
                    });
                }
            }
            if let Some(bbox) = t1_bbox {
                for f in &footprints {
                    if bed_of_plant[f.plant].is_some()
                        || shared_root_stores[f.plant] > 0
                        || overtopping_bed_pixels[f.plant] > 0
                        || f.rect.intersection(bbox).is_none()
                    {
                        continue;
                    }
                    for &(pixel, min_t1_up) in t1_root_pixels.values() {
                        if f.up_m >= min_t1_up && f.rect.intersection(pixel).is_some() {
                            overtopping_tier1_root_pixels[f.plant] += 1;
                        }
                    }
                }
            }
            Some(footprints)
        } else if let Some(canopy_grid) = self.horizontal_canopy_grid() {
            let cell_width = canopy_grid.width_m.0;
            let cell_area = cell_width * cell_width;
            let mut bed_cells = BTreeSet::new();
            for (idx, p) in plants.iter().enumerate() {
                if let Some(bed_idx) = bed_of_plant[idx]
                    && p.leaf_area_m2 > 0.
                {
                    bed_cells.insert(p.canopy_cell.0);
                    per_bed_optical_pixels[bed_idx].insert((p.canopy_cell.0, 0, 0));
                    per_bed_coarsest_optical[bed_idx] = Some(cell_width);
                }
            }
            for (idx, p) in plants.iter().enumerate() {
                if bed_of_plant[idx].is_none()
                    && p.leaf_area_m2 > 0.
                    && bed_cells.contains(&p.canopy_cell.0)
                {
                    overtopping_bed_pixels[idx] = 1;
                    overtopping_bed_area_m2[idx] = cell_area;
                    optical_priority_score[idx] = p.leaf_area_m2;
                }
            }
            let mut t1_root_cells = BTreeSet::new();
            for (idx, p) in plants.iter().enumerate() {
                if bed_of_plant[idx].is_none() && shared_root_stores[idx] > 0 && p.leaf_area_m2 > 0.
                {
                    t1_root_cells.insert(p.canopy_cell.0);
                }
            }
            for (idx, p) in plants.iter().enumerate() {
                if bed_of_plant[idx].is_none()
                    && shared_root_stores[idx] == 0
                    && overtopping_bed_pixels[idx] == 0
                    && p.leaf_area_m2 > 0.
                    && t1_root_cells.contains(&p.canopy_cell.0)
                {
                    overtopping_tier1_root_pixels[idx] = 1;
                }
            }
            None
        } else {
            None
        };

        let mut tiers = Vec::with_capacity(plants.len());
        let mut plant_rows = Vec::with_capacity(plants.len());
        let mut warnings = Vec::new();
        let (mut decision_bed_records, mut tier1_records, mut tier2_records, mut tier3_records) =
            (0usize, 0usize, 0usize, 0usize);
        let (mut tier1_cohorts, mut tier2_cohorts, mut tier3_cohorts) = (0usize, 0usize, 0usize);

        for (idx, p) in plants.iter().enumerate() {
            let is_cohort = p.cohort.is_some();
            let tier = if bed_of_plant[idx].is_some() {
                decision_bed_records += 1;
                CouplingTier::DecisionBed
            } else if shared_root_stores[idx] > 0 || overtopping_bed_pixels[idx] > 0 {
                tier1_records += 1;
                if is_cohort {
                    tier1_cohorts += 1;
                }
                CouplingTier::Tier1
            } else if overtopping_tier1_root_pixels[idx] > 0 {
                tier2_records += 1;
                if is_cohort {
                    tier2_cohorts += 1;
                }
                CouplingTier::Tier2
            } else {
                tier3_records += 1;
                if is_cohort {
                    tier3_cohorts += 1;
                }
                CouplingTier::Tier3
            };
            tiers.push(tier);

            if is_cohort && tier != CouplingTier::Tier3 {
                let message = match tier {
                    CouplingTier::DecisionBed => format!(
                        "Cohort {} ({} stems) is inside decision bed '{}'; within-class exposure and root distribution are unknown and bed ranking may be biased.",
                        p.id.0,
                        p.stems(),
                        beds[bed_of_plant[idx].unwrap()].name
                    ),
                    CouplingTier::Tier1 => format!(
                        "Cohort {} ({} stems) overlaps decision-bed supports (Tier 1: {} shared root stores, {} overtopping optical pixels); within-class exposure and root distribution are unknown and bed ranking may be biased.",
                        p.id.0,
                        p.stems(),
                        shared_root_stores[idx],
                        overtopping_bed_pixels[idx]
                    ),
                    CouplingTier::Tier2 => format!(
                        "Cohort {} ({} stems) overtops a Tier 1 root competitor (Tier 2: {} optical pixels); within-class exposure and root distribution are unknown and bed ranking may be biased.",
                        p.id.0,
                        p.stems(),
                        overtopping_tier1_root_pixels[idx]
                    ),
                    CouplingTier::Tier3 => unreachable!(),
                };
                warnings.push(CohortOverlapWarning {
                    plant_id: p.id,
                    stems: p.stems(),
                    tier,
                    shared_root_stores: shared_root_stores[idx],
                    overtopping_bed_pixels: overtopping_bed_pixels[idx],
                    overtopping_tier1_root_pixels: overtopping_tier1_root_pixels[idx],
                    message,
                });
            }

            plant_rows.push(PlantCoupling {
                plant_id: p.id,
                stems: p.stems(),
                is_cohort,
                tier,
                bed_name: bed_of_plant[idx].map(|b| beds[b].name.clone()),
                shared_root_stores: shared_root_stores[idx],
                shared_root_weight: shared_root_weight[idx],
                root_priority_score: root_priority_score[idx],
                overtopping_bed_pixels: overtopping_bed_pixels[idx],
                overtopping_bed_area_m2: overtopping_bed_area_m2[idx],
                optical_priority_score: optical_priority_score[idx],
                overtopping_tier1_root_pixels: overtopping_tier1_root_pixels[idx],
                inside_irrigation_root_share: inside_shares[idx],
            });
        }

        // Per-bed summaries and grid coarseness check.
        let mut grid_coarseness_warning = false;
        let mut bed_summaries = Vec::with_capacity(beds.len());
        for (bed_idx, bed) in beds.iter().enumerate() {
            let mut decision_records = 0usize;
            let mut decision_stems = 0u64;
            let mut decision_cohorts = 0usize;
            let mut min_share: Option<f64> = None;
            let mut sum_share = 0.0f64;
            for (idx, p) in plants.iter().enumerate() {
                if bed_of_plant[idx] == Some(bed_idx) {
                    decision_records += 1;
                    decision_stems += u64::from(p.stems());
                    if p.cohort.is_some() {
                        decision_cohorts += 1;
                    }
                    if let Some(share) = inside_shares[idx] {
                        min_share = Some(min_share.map_or(share, |m| m.min(share)));
                        sum_share += share;
                    }
                }
            }
            let min_bed_side = (bed.bounds.east_m - bed.bounds.west_m)
                .min(bed.bounds.north_m - bed.bounds.south_m);
            let limit = min_bed_side + 1e-9;
            let coarse_soil = match self.physical_soil_axes() {
                Some(axes) => axes.overlapping(bed.bounds).any(|column| {
                    let cell = axes.bounds(column);
                    cell.east_m - cell.west_m > limit || cell.north_m - cell.south_m > limit
                }),
                None => grid.width_m.0 > limit,
            };
            grid_coarseness_warning |=
                coarse_soil || per_bed_coarsest_optical[bed_idx].is_some_and(|w| w > limit);
            let mean_share = (decision_records > 0).then(|| sum_share / decision_records as f64);
            let partial_root_footprint_warning = min_share.is_some_and(|s| s < 1. - 1e-9);
            bed_summaries.push(BedCouplingSummary {
                name: bed.name.clone(),
                bounds: bed.bounds,
                irrigation_area: bed.irrigation_area,
                decision_records,
                decision_stems,
                decision_cohorts,
                root_stores: per_bed_stores[bed_idx].len(),
                optical_pixels: per_bed_optical_pixels[bed_idx].len(),
                coarsest_optical_width_m: per_bed_coarsest_optical[bed_idx],
                min_inside_irrigation_root_share: min_share,
                mean_inside_irrigation_root_share: mean_share,
                partial_root_footprint_warning,
            });
        }

        // Optional direct solar-ray screen for Tier 3 crowns (oblique tree shade warning).
        let (sun_path_screen, tier3_oblique_sun_path_flags) = if let Some(end) = window_end {
            let start = state.at;
            let step = self.step_seconds();
            let sample = max_sample_seconds.unwrap_or(self.light_sample_seconds());
            if !(1..=step).contains(&sample) {
                return Err(Error::Invalid(
                    "bed coupling light sampling must be between one second and the biological step",
                ));
            }
            if start >= end || end > self.garden().end_exclusive() {
                return Err(Error::Invalid(
                    "bed coupling window must be increasing and inside forcing coverage",
                ));
            }
            if let Some(footprints) = &crown_footprints {
                let tier3_planes: Vec<_> = footprints
                    .iter()
                    .filter(|f| tiers[f.plant] == CouplingTier::Tier3)
                    .map(|f| (f.plant, f.rect, f.up_m))
                    .collect();
                let flags = if tier3_planes.is_empty() {
                    Vec::new()
                } else {
                    self.screen_tier3_sun_paths(
                        beds,
                        &bed_of_plant,
                        &tier3_planes,
                        start,
                        end,
                        sample,
                        &mut cancelled,
                    )?
                };
                let screen = SunPathScreen {
                    start_utc_s: start,
                    end_utc_s: end,
                    sample_seconds: sample,
                    crown_supports: OPENING_STATE_CROWNS,
                };
                (Some(screen), flags)
            } else {
                (None, Vec::new())
            }
        } else {
            (None, Vec::new())
        };

        let allocation_timing = if self
            .world
            .scenario
            .organ_allocation
            .as_ref()
            .and_then(|a| a.timing.as_deref())
            == Some(DAILY_ALLOCATION)
        {
            DAILY_ALLOCATION
        } else {
            "per-step"
        };
        let optical_model = if self.world.scenario.crown_light.is_some() {
            CROWN_MODEL
        } else if let Some(model) = self.world.scenario.canopy_model {
            model.id()
        } else {
            "none"
        };
        let soil_model = if self.world.mesh.is_some() {
            FOOTPRINT_MODEL
        } else if !self.world.bottoms_m.is_empty() {
            LAYERED_MODEL
        } else {
            MODEL
        };

        Ok(BedCouplingReport {
            format: BED_COUPLING_FORMAT,
            at_utc_s: state.at,
            sun_path_screen,
            allocation_timing,
            optical_model,
            soil_model,
            scenario_sha256: self.input_hash().into(),
            manifest_sha256: self.manifest_hash()?,
            state_sha256: state.hash()?,
            report_code_sha256: checksum(include_bytes!("bed_coupling.rs")),
            decision_bed_records,
            tier1_records,
            tier2_records,
            tier3_records,
            tier1_cohorts,
            tier2_cohorts,
            tier3_cohorts,
            tier3_classification: TIER3_CLASSIFICATION,
            unmodelled_processes: vec!["oblique_tree_to_tree_shade", "lateral_soil_water_flow"],
            fixed_root_share_note: FIXED_ROOT_SHARE_NOTE,
            grid_coarseness_warning,
            beds: bed_summaries,
            plants: plant_rows,
            cohort_overlap_warnings: warnings,
            oblique_sun_path_checked: sun_path_screen.is_some(),
            tier3_oblique_sun_path_flags,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn screen_tier3_sun_paths(
        &self,
        beds: &[BedWateringTarget],
        bed_of_plant: &[Option<usize>],
        tier3_planes: &[(usize, PlotRect, f64)],
        start: Tick,
        end: Tick,
        sample: i64,
        cancelled: &mut impl FnMut() -> bool,
    ) -> Result<Vec<ObliqueSunPathFlag>> {
        let state = self.state();
        let garden = self.garden();
        let origin = garden.start();
        let step = self.step_seconds();
        let first_step = (start.0 - origin.0) / step;
        let last_step = (end.0 - 1 - origin.0) / step;

        // Sample ground-level receivers at each decision-bed tree (or bed center if empty),
        // matching the site_light::crown_path_exposure ray geometry.
        let mut receivers: Vec<Vec<(f64, f64, f64)>> = vec![Vec::new(); beds.len()];
        for (idx, p) in state.plants.iter().enumerate() {
            if let Some(bed_idx) = bed_of_plant[idx] {
                let ground_up = garden
                    .geometry()
                    .map_or(0., |g| g.elevation(p.east_m, p.north_m));
                receivers[bed_idx].push((p.east_m, p.north_m, ground_up));
            }
        }
        for (bed_idx, bed) in beds.iter().enumerate() {
            if receivers[bed_idx].is_empty() {
                let east = 0.5 * (bed.bounds.west_m + bed.bounds.east_m);
                let north = 0.5 * (bed.bounds.south_m + bed.bounds.north_m);
                let ground_up = garden.geometry().map_or(0., |g| g.elevation(east, north));
                receivers[bed_idx].push((east, north, ground_up));
            } else {
                receivers[bed_idx].sort_unstable_by(|a, b| {
                    a.0.total_cmp(&b.0)
                        .then_with(|| a.1.total_cmp(&b.1))
                        .then_with(|| a.2.total_cmp(&b.2))
                });
                receivers[bed_idx].dedup();
            }
        }

        let mut tallies: BTreeMap<(usize, usize), (i64, Option<f64>)> = BTreeMap::new();
        let mut hit_this_step = BTreeSet::new();
        let mut work = 0u64;
        let mut at = start.0;

        while at < end.0 {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            let offset = (at - origin.0) % step;
            let remaining = (step - offset).min(end.0 - at);
            let duration = garden.sample_duration(Tick(at), sample.min(remaining))?;
            let midpoint = Tick(at + duration / 2);
            let site = self.garden_at(midpoint);
            let conditions = site.conditions(midpoint)?;
            work = work.saturating_add(1);
            if conditions.sun_above_horizon() {
                let sun = conditions.sun_direction();
                let beam = conditions.direct_horizontal_ppfd();
                let to_mol = duration as f64 * 1e-6;
                hit_this_step.clear();
                for (bed_idx, points) in receivers.iter().enumerate() {
                    for &(east, north, sensor_up) in points {
                        let (shaded, _) = conditions.light(east, north, 0.);
                        if shaded {
                            continue;
                        }
                        work = work.saturating_add(tier3_planes.len() as u64);
                        self.replay_budget()
                            .check((last_step - first_step + 1) as u64, work)?;
                        for &(plant_idx, rect, up_m) in tier3_planes {
                            if up_m <= sensor_up {
                                continue;
                            }
                            let distance = (up_m - sensor_up) / sun.up;
                            if rect
                                .contains(east + distance * sun.east, north + distance * sun.north)
                            {
                                hit_this_step.insert((bed_idx, plant_idx));
                            }
                        }
                    }
                }
                for &(bed_idx, plant_idx) in &hit_this_step {
                    let entry = tallies.entry((bed_idx, plant_idx)).or_insert((0, Some(0.)));
                    entry.0 += duration;
                    entry.1 = entry.1.zip(beam).map(|(sum, b)| sum + b * to_mol);
                }
            }
            at += duration;
        }

        let mut flags: Vec<_> = tallies
            .into_iter()
            .map(
                |((bed_idx, plant_idx), (crossing_seconds, crossing_beam_mol_m2))| {
                    let p = &state.plants[plant_idx];
                    ObliqueSunPathFlag {
                        bed_name: beds[bed_idx].name.clone(),
                        tier3_plant_id: p.id,
                        stems: p.stems(),
                        is_cohort: p.cohort.is_some(),
                        crossing_seconds,
                        crossing_beam_mol_m2,
                    }
                },
            )
            .collect();
        flags.sort_by(|a, b| {
            a.bed_name
                .cmp(&b.bed_name)
                .then_with(|| a.tier3_plant_id.cmp(&b.tier3_plant_id))
        });
        Ok(flags)
    }
}

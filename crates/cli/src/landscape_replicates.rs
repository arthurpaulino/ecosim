//! Stochastic replicates of a cohort landscape scenario, with across-replicate summary
//! statistics and georeferenced Esri ASCII rasters (roadmap item B7).
//!
//! A replicate is the given scenario with every declared landscape seed replaced, run through
//! `ecosim::living::Run` to the end of its forcing. This module only reads committed states.
//! The arithmetic it adds is unit conversion, per-cell sums over cohorts and the statistics.
use ecosim::{
    Grid, Tick, checksum,
    forest_map::ProjectedOrigin,
    living::{
        CohortLandscapeState, LANDSCAPE_FIRE_MODEL, LANDSCAPE_HARVEST_MODEL, LANDSCAPE_WIND_MODEL,
        Run, SECONDS_PER_YEAR, State,
    },
};
use serde::Serialize;
use serde_json::Value;
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const FORMAT: &str = "landscape-replicates";
const RASTER_FORMAT: &str = "landscape-replicate-rasters";
/// Megagrams of carbon per mole of carbon (12.011 g/mol), as in the inventory experiments.
const MG_C_PER_MOL: f64 = 12.011e-6;
const NODATA: f64 = -9999.0;
const MAX_REPLICATES: u32 = 10_000;
const MAX_PRJ_BYTES: usize = 64 * 1024;
const USAGE: &str = "usage: nature landscape-replicates SCENARIO --seeds N [--first-seed S] [--every YEARS] [--out DIR --epsg CODE --west M --south M [--prj WKT_FILE] [--all-years] [--species-rasters]]";

/// Scenario blocks that carry their own `seed`. Every one that is present is replaced.
const SEEDED_BLOCKS: [&str; 4] = [
    "cohort_landscape",
    "landscape_fire",
    "landscape_wind",
    "landscape_harvest",
];

/// A disturbance process and the counters its receipt keeps in `State::process_states`.
struct Disturbance {
    block: &'static str,
    id: &'static str,
    cells: &'static str,
    events: &'static str,
    events_meaning: &'static str,
}

const DISTURBANCES: [Disturbance; 3] = [
    Disturbance {
        block: "landscape_fire",
        id: LANDSCAPE_FIRE_MODEL,
        cells: "cumulative_burned_cells",
        events: "cumulative_events",
        events_meaning: "ignitions that found fuel, plus prescribed burns",
    },
    Disturbance {
        block: "landscape_wind",
        id: LANDSCAPE_WIND_MODEL,
        cells: "cumulative_affected_cells",
        events: "cumulative_events",
        events_meaning: "storms that started on a stocked cell, plus prescribed storms",
    },
    Disturbance {
        block: "landscape_harvest",
        id: LANDSCAPE_HARVEST_MODEL,
        cells: "cumulative_harvested_cells",
        events: "cumulative_harvested_stands",
        events_meaning: "stand entries",
    },
];

pub(crate) struct Options {
    scenario: String,
    seeds: u32,
    first_seed: u64,
    every_years: Option<u32>,
    out: Option<PathBuf>,
    epsg: Option<u32>,
    west_m: Option<f64>,
    south_m: Option<f64>,
    prj: Option<String>,
    all_years: bool,
    species_rasters: bool,
}

pub(crate) fn parse_args(args: &[String]) -> Result<Options> {
    let mut opts = Options {
        scenario: String::new(),
        seeds: 0,
        first_seed: 1,
        every_years: None,
        out: None,
        epsg: None,
        west_m: None,
        south_m: None,
        prj: None,
        all_years: false,
        species_rasters: false,
    };
    let mut i = 0;
    let value = |i: usize| -> Result<&String> {
        args.get(i + 1)
            .ok_or_else(|| format!("missing value after {}\n{USAGE}", args[i]).into())
    };
    while i < args.len() {
        match args[i].as_str() {
            "--seeds" => opts.seeds = value(i)?.parse()?,
            "--first-seed" => opts.first_seed = value(i)?.parse()?,
            "--every" => opts.every_years = Some(value(i)?.parse()?),
            "--out" => opts.out = Some(PathBuf::from(value(i)?)),
            "--epsg" => opts.epsg = Some(value(i)?.parse()?),
            "--west" => opts.west_m = Some(value(i)?.parse()?),
            "--south" => opts.south_m = Some(value(i)?.parse()?),
            "--prj" => opts.prj = Some(value(i)?.clone()),
            "--all-years" => {
                opts.all_years = true;
                i += 1;
                continue;
            }
            "--species-rasters" => {
                opts.species_rasters = true;
                i += 1;
                continue;
            }
            other if other.starts_with("--") => {
                return Err(
                    format!("unknown landscape-replicates option: {other}\n{USAGE}").into(),
                );
            }
            path if opts.scenario.is_empty() => {
                opts.scenario = path.to_owned();
                i += 1;
                continue;
            }
            _ => return Err(USAGE.into()),
        }
        i += 2;
    }
    if opts.scenario.is_empty() || opts.seeds == 0 || opts.seeds > MAX_REPLICATES {
        return Err(format!("{USAGE}\n--seeds is between 1 and {MAX_REPLICATES}").into());
    }
    if opts.first_seed.checked_add(u64::from(opts.seeds)).is_none() {
        return Err("--first-seed plus --seeds exceeds the seed range".into());
    }
    if opts.every_years == Some(0) {
        return Err("--every must be a positive number of years".into());
    }
    let georeference = opts.epsg.is_some() || opts.west_m.is_some() || opts.south_m.is_some();
    if opts.out.is_some() {
        if opts.epsg.is_none() || opts.west_m.is_none() || opts.south_m.is_none() {
            return Err("--out needs --epsg CODE --west M --south M: the projected coordinate system and the grid's south-west corner. Rasters are not written without them.".into());
        }
    } else if georeference || opts.prj.is_some() || opts.all_years || opts.species_rasters {
        return Err("--epsg, --west, --south, --prj, --all-years and --species-rasters only apply with --out DIR".into());
    }
    Ok(opts)
}

#[derive(Clone, Serialize)]
struct Stats {
    n: usize,
    mean: f64,
    /// Sample standard deviation (n - 1). Absent with one replicate.
    sd: Option<f64>,
    min: f64,
    p05: f64,
    p50: f64,
    p95: f64,
    max: f64,
}

/// Linear interpolation between order statistics at rank (n - 1) p, counted from zero.
fn percentile(sorted: &[f64], p: f64) -> f64 {
    let rank = (sorted.len() - 1) as f64 * p;
    let below = rank.floor() as usize;
    let above = (below + 1).min(sorted.len() - 1);
    let (a, b) = (sorted[below], sorted[above]);
    (a + (b - a) * (rank - below as f64)).clamp(a, b)
}

fn stats(values: &[f64]) -> Stats {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let (min, max) = (sorted[0], sorted[n - 1]);
    // Rounding in the sum must not push the mean of near-equal values outside their range.
    let mean = (sorted.iter().sum::<f64>() / n as f64).clamp(min, max);
    let sd = (n > 1)
        .then(|| (sorted.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt());
    Stats {
        n,
        mean,
        sd,
        min,
        p05: percentile(&sorted, 0.05),
        p50: percentile(&sorted, 0.50),
        p95: percentile(&sorted, 0.95),
        max,
    }
}

#[derive(Clone, Serialize)]
struct DisturbanceCount {
    cells: u64,
    events: u64,
}

/// Landscape totals of one replicate at one reporting boundary.
#[derive(Clone, Serialize)]
struct Observation {
    live_carbon_mg_c_ha: f64,
    live_aboveground_carbon_mg_c_ha: f64,
    stems_per_ha: f64,
    dead_wood_mg_c_ha: f64,
    litter_mg_c_ha: f64,
    species_share_of_live_carbon: Vec<f64>,
    #[serde(skip)]
    disturbance: Vec<DisturbanceCount>,
}

struct Plan {
    grid: Grid,
    cells: usize,
    area_ha: f64,
    cell_area_ha: f64,
    start: Tick,
    years: u32,
    every_years: u32,
    report_years: Vec<u32>,
    raster_years: Vec<u32>,
    taxa: Vec<String>,
    declared: Vec<&'static Disturbance>,
}

impl Plan {
    fn tick(&self, year: u32) -> Tick {
        Tick(self.start.0 + i64::from(year) * SECONDS_PER_YEAR)
    }
}

fn landscape(state: &State) -> Result<&CohortLandscapeState> {
    Ok(state
        .cohort_landscape
        .as_deref()
        .ok_or("the scenario has no cohort_landscape block")?)
}

fn plan(base: &Value, run: &Run, opts: &Options) -> Result<Plan> {
    let l = landscape(run.state())?;
    let grid = Grid {
        columns: l.grid.columns,
        rows: l.grid.rows,
        width_m: l.grid.width_m,
    };
    let cells = l.grid.cells()?;
    let cell_area_ha = l.grid.cell_area_m2() / 10_000.0;
    let start = run.garden().start();
    let span = run.garden().end_exclusive().0 - start.0;
    if span <= 0 || span % SECONDS_PER_YEAR != 0 {
        return Err(
            "landscape-replicates needs forcing that covers a whole number of 365-day years".into(),
        );
    }
    let years = u32::try_from(span / SECONDS_PER_YEAR)?;
    let clock_seconds = base["cohort_landscape"]["step_seconds"]
        .as_i64()
        .ok_or("cohort_landscape.step_seconds is missing")?;
    let on_clock = |years: u32| {
        let seconds = i64::from(years) * SECONDS_PER_YEAR;
        seconds % clock_seconds == 0 && seconds % run.step_seconds() == 0
    };
    let every_years = match opts.every_years {
        Some(every) => every,
        // Ten years where the cohort clock allows it, otherwise the clock's own step.
        None if on_clock(10) => 10,
        None => u32::try_from((clock_seconds / SECONDS_PER_YEAR).max(1))?,
    };
    if !on_clock(every_years) {
        return Err(format!(
            "--every {every_years} is not a whole number of cohort clock steps ({clock_seconds} s)"
        )
        .into());
    }
    let mut report_years: Vec<u32> = (0..=years).step_by(every_years as usize).collect();
    if report_years.last() != Some(&years) {
        if !on_clock(years) {
            return Err("the forcing does not end on a cohort clock boundary".into());
        }
        report_years.push(years);
    }
    let raster_years = match (&opts.out, opts.all_years) {
        (None, _) => Vec::new(),
        (Some(_), true) => report_years.clone(),
        (Some(_), false) => vec![years],
    };
    Ok(Plan {
        grid,
        cells,
        area_ha: cells as f64 * cell_area_ha,
        cell_area_ha,
        start,
        years,
        every_years,
        report_years,
        raster_years,
        taxa: l
            .species_summaries
            .iter()
            .map(|s| s.taxon.clone())
            .collect(),
        declared: DISTURBANCES
            .iter()
            .filter(|d| {
                base.get(d.block)
                    .and_then(|v| v.get("model"))
                    .and_then(Value::as_str)
                    == Some(d.id)
            })
            .collect(),
    })
}

fn observe(state: &State, plan: &Plan) -> Result<Observation> {
    let l = landscape(state)?;
    let per_ha = MG_C_PER_MOL / plan.area_ha;
    let by_species: Vec<f64> = l
        .species_summaries
        .iter()
        .map(|s| s.leaf_mol_c + s.wood_mol_c + s.root_mol_c + s.reserve_mol_c)
        .collect();
    let live: f64 = by_species.iter().sum();
    let above: f64 = l
        .species_summaries
        .iter()
        .map(|s| s.leaf_mol_c + s.wood_mol_c)
        .sum();
    let mut disturbance = Vec::with_capacity(plan.declared.len());
    for d in &plan.declared {
        // A process that has not ticked yet has no receipt: nothing has been affected.
        let count = |field: &str| match state.process_states.get(d.id) {
            None => Ok(0),
            Some(receipt) => receipt[field]
                .as_u64()
                .ok_or_else(|| format!("{} keeps no {field} counter", d.id)),
        };
        disturbance.push(DisturbanceCount {
            cells: count(d.cells)?,
            events: count(d.events)?,
        });
    }
    Ok(Observation {
        live_carbon_mg_c_ha: l.total_live_carbon_mol_c * per_ha,
        live_aboveground_carbon_mg_c_ha: above * per_ha,
        stems_per_ha: l.total_stems as f64 / plan.area_ha,
        dead_wood_mg_c_ha: l.total_dead_wood_mol_c * per_ha,
        litter_mg_c_ha: l.total_litter_mol_c * per_ha,
        species_share_of_live_carbon: by_species
            .iter()
            .map(|c| if live > 0.0 { c / live } else { 0.0 })
            .collect(),
        disturbance,
    })
}

/// Per-cell values of one state, indexed by the engine's cell number.
struct Layers {
    above_mg_c_ha: Vec<f64>,
    /// Live carbon of each species (all four pools), `[species][cell]`.
    species_mg_c_ha: Vec<Vec<f64>>,
    oldest_years: Vec<Option<u16>>,
}

fn layers(l: &CohortLandscapeState, plan: &Plan) -> Layers {
    let per_ha = MG_C_PER_MOL / plan.cell_area_ha;
    let mut out = Layers {
        above_mg_c_ha: vec![0.0; plan.cells],
        species_mg_c_ha: vec![vec![0.0; plan.cells]; plan.taxa.len()],
        oldest_years: vec![None; plan.cells],
    };
    for cell in 0..plan.cells {
        for c in l.cell_cohorts(cell) {
            out.above_mg_c_ha[cell] += (c.wood_mol_c + c.leaf_mol_c) * per_ha;
            out.species_mg_c_ha[usize::from(c.species)][cell] += c.total_carbon_mol_c() * per_ha;
            out.oldest_years[cell] = out.oldest_years[cell].max(Some(c.age_years));
        }
    }
    out
}

/// Species with the most live carbon in a cell. Ties go to the lower index; no carbon, no value.
fn dominant(species: &[Vec<f64>], cell: usize) -> Option<f64> {
    let mut best: Option<(usize, f64)> = None;
    for (index, layer) in species.iter().enumerate() {
        if layer[cell] > best.map_or(0.0, |(_, carbon)| carbon) {
            best = Some((index, layer[cell]));
        }
    }
    best.map(|(index, _)| index as f64)
}

/// Sums over replicates for the across-replicate mean rasters of one year.
struct MeanLayers {
    above: Vec<f64>,
    species: Vec<Vec<f64>>,
    age_sum: Vec<f64>,
    age_n: Vec<u32>,
}

impl MeanLayers {
    fn new(plan: &Plan) -> Self {
        Self {
            above: vec![0.0; plan.cells],
            species: vec![vec![0.0; plan.cells]; plan.taxa.len()],
            age_sum: vec![0.0; plan.cells],
            age_n: vec![0; plan.cells],
        }
    }

    fn add(&mut self, layers: &Layers) {
        for (sum, v) in self.above.iter_mut().zip(&layers.above_mg_c_ha) {
            *sum += v;
        }
        for (sums, values) in self.species.iter_mut().zip(&layers.species_mg_c_ha) {
            for (sum, v) in sums.iter_mut().zip(values) {
                *sum += v;
            }
        }
        for (cell, age) in layers.oldest_years.iter().enumerate() {
            if let Some(age) = age {
                self.age_sum[cell] += f64::from(*age);
                self.age_n[cell] += 1;
            }
        }
    }
}

/// Stand number of every cell under the scenario's harvest stand map, if it declares one.
/// The block rule repeats `StandTopology::build` in `landscape_harvest.rs`.
fn stand_ids(base: &Value, grid: &Grid) -> Result<Option<Vec<u32>>> {
    let map = &base["landscape_harvest"]["stand_map"];
    let (cols, rows) = (grid.columns as usize, grid.rows as usize);
    match map["kind"].as_str() {
        None => Ok(None),
        Some("blocks") => {
            let side = |key: &str| -> Result<usize> {
                Ok((map[key].as_u64().ok_or("harvest stand block size")? as usize).max(1))
            };
            let (width, height) = (side("stand_width_cells")?, side("stand_height_cells")?);
            let stand_cols = cols.div_ceil(width);
            Ok(Some(
                (0..rows * cols)
                    .map(|cell| {
                        ((cell / cols / height) * stand_cols + (cell % cols) / width) as u32 + 1
                    })
                    .collect(),
            ))
        }
        Some("explicit") => {
            let ids: Vec<u32> = serde_json::from_value(map["cell_stand_id"].clone())?;
            if ids.len() != rows * cols {
                return Err("harvest stand map does not cover the grid".into());
            }
            Ok(Some(ids))
        }
        Some(other) => Err(format!("unknown harvest stand map kind: {other}").into()),
    }
}

/// Years since each cell's stand was last entered for harvest, from the harvest receipt.
fn years_since_harvest(state: &State, stands: &[u32], year: u32) -> Result<Vec<Option<f64>>> {
    let last = state
        .process_states
        .get(LANDSCAPE_HARVEST_MODEL)
        .map(|receipt| {
            receipt["stand_last_harvest_year"]
                .as_object()
                .ok_or("the harvest receipt keeps no stand_last_harvest_year")
        })
        .transpose()?;
    Ok(stands
        .iter()
        .map(|stand| {
            last?
                .get(&stand.to_string())?
                .as_i64()
                .map(|entered| (i64::from(year) - entered) as f64)
        })
        .collect())
}

#[derive(Serialize)]
struct FileEntry {
    file: String,
    prj: String,
    variable: &'static str,
    units: &'static str,
    year: u32,
    utc_s: i64,
    /// `replicate` for one seed, `across_replicate_mean` for the mean over all seeds.
    source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    seed: Option<u64>,
    replicates: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    species_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taxon: Option<String>,
    data_cells: usize,
    nodata_cells: usize,
    /// Mean of the cells that hold data. Absent for the categorical species raster.
    #[serde(skip_serializing_if = "Option::is_none")]
    mean_over_data_cells: Option<f64>,
    sha256: String,
}

/// Esri ASCII grid text. The engine numbers cells from the south-west corner, west to east and
/// then northwards; the file starts with the northern row, so rows are written in reverse.
fn ascii_grid(grid: &Grid, origin: &ProjectedOrigin, values: &[Option<f64>]) -> String {
    let (cols, rows) = (grid.columns as usize, grid.rows as usize);
    let mut text = String::with_capacity(values.len() * 8 + 128);
    let _ = writeln!(
        text,
        "ncols {cols}\nnrows {rows}\nxllcorner {}\nyllcorner {}\ncellsize {}\nNODATA_value {NODATA}",
        origin.west_m, origin.south_m, grid.width_m.0
    );
    for row in (0..rows).rev() {
        for col in 0..cols {
            if col > 0 {
                text.push(' ');
            }
            // Shortest decimal text that reads back as the same 64-bit value.
            let _ = write!(text, "{}", values[row * cols + col].unwrap_or(NODATA));
        }
        text.push('\n');
    }
    text
}

struct RasterWriter<'a> {
    dir: &'a Path,
    grid: Grid,
    origin: ProjectedOrigin,
    wkt: &'a str,
    replicates: u32,
    species_rasters: bool,
    start: Tick,
    files: Vec<FileEntry>,
}

/// Cell values of one replicate, or of the mean, at one year.
struct CellSet<'a> {
    above: &'a [f64],
    species: &'a [Vec<f64>],
    oldest: &'a [Option<f64>],
}

struct Layer<'a> {
    variable: &'static str,
    units: &'static str,
    /// File name stem before the year, such as `live_aboveground_carbon`.
    stem: String,
    categorical: bool,
    species: Option<(usize, &'a str)>,
}

impl RasterWriter<'_> {
    fn write(
        &mut self,
        layer: &Layer<'_>,
        year: u32,
        seed: Option<u64>,
        values: &[Option<f64>],
    ) -> Result<()> {
        let suffix = seed.map_or_else(|| "mean".to_owned(), |s| format!("seed{s}"));
        let name = format!("{}_y{year:04}_{suffix}", layer.stem);
        let text = ascii_grid(&self.grid, &self.origin, values);
        std::fs::write(self.dir.join(format!("{name}.asc")), &text)?;
        std::fs::write(self.dir.join(format!("{name}.prj")), self.wkt)?;
        let data: Vec<f64> = values.iter().flatten().copied().collect();
        self.files.push(FileEntry {
            file: format!("{name}.asc"),
            prj: format!("{name}.prj"),
            variable: layer.variable,
            units: layer.units,
            year,
            utc_s: self.start.0 + i64::from(year) * SECONDS_PER_YEAR,
            source: if seed.is_some() {
                "replicate"
            } else {
                "across_replicate_mean"
            },
            seed,
            replicates: if seed.is_some() { 1 } else { self.replicates },
            species_index: layer.species.map(|(index, _)| index),
            taxon: layer.species.map(|(_, taxon)| taxon.to_owned()),
            data_cells: data.len(),
            nodata_cells: values.len() - data.len(),
            mean_over_data_cells: (!layer.categorical && !data.is_empty())
                .then(|| data.iter().sum::<f64>() / data.len() as f64),
            sha256: checksum(text.as_bytes()),
        });
        Ok(())
    }

    /// The layers shared by one replicate and the across-replicate mean.
    fn write_set(
        &mut self,
        plan: &Plan,
        year: u32,
        seed: Option<u64>,
        set: &CellSet<'_>,
    ) -> Result<()> {
        let CellSet {
            above,
            species,
            oldest,
        } = *set;
        let some = |values: &[f64]| values.iter().copied().map(Some).collect::<Vec<_>>();
        self.write(
            &Layer {
                variable: "live aboveground carbon (wood and leaf)",
                units: "Mg C/ha",
                stem: "live_aboveground_carbon".into(),
                categorical: false,
                species: None,
            },
            year,
            seed,
            &some(above),
        )?;
        let leading: Vec<Option<f64>> = (0..plan.cells)
            .map(|cell| dominant(species, cell))
            .collect();
        self.write(
            &Layer {
                variable: if seed.is_some() {
                    "species with the most live carbon in the cell"
                } else {
                    "species with the most live carbon in the across-replicate mean"
                },
                units: "species index (see species_legend)",
                stem: "dominant_species".into(),
                categorical: true,
                species: None,
            },
            year,
            seed,
            &leading,
        )?;
        self.write(
            &Layer {
                variable: if seed.is_some() {
                    "age of the oldest cohort"
                } else {
                    "mean age of the oldest cohort over the replicates in which the cell holds cohorts"
                },
                units: "years",
                stem: "oldest_cohort_age".into(),
                categorical: false,
                species: None,
            },
            year,
            seed,
            oldest,
        )?;
        if self.species_rasters {
            for (index, values) in species.iter().enumerate() {
                self.write(
                    &Layer {
                        variable: "live carbon of one species (leaf, wood, root and reserve)",
                        units: "Mg C/ha",
                        stem: format!("species{index:02}_live_carbon"),
                        categorical: false,
                        species: Some((index, plan.taxa[index].as_str())),
                    },
                    year,
                    seed,
                    &some(values),
                )?;
            }
        }
        Ok(())
    }
}

/// WKT for the `.prj` sidecars and a sentence saying where it came from.
fn projection_wkt(epsg: u32, supplied: Option<&str>) -> Result<(String, String)> {
    if let Some(path) = supplied {
        let bytes = crate::read_limited(path, MAX_PRJ_BYTES)?;
        let wkt = String::from_utf8(bytes)?.trim().to_owned();
        if !(wkt.starts_with("PROJCS[") || wkt.starts_with("PROJCRS[")) {
            return Err("--prj must be the WKT of a projected coordinate system (PROJCS[...] or PROJCRS[...])".into());
        }
        let note = format!(
            "WKT copied from the --prj file (SHA-256 {}). It was not checked against EPSG:{epsg}.",
            checksum(wkt.as_bytes())
        );
        return Ok((wkt, note));
    }
    let (zone, south) = match epsg {
        32601..=32660 => (epsg - 32600, false),
        32701..=32760 => (epsg - 32700, true),
        _ => {
            return Err(format!(
                "EPSG:{epsg} needs --prj WKT_FILE. Only WGS 84 / UTM zones (EPSG:32601 to 32660 and 32701 to 32760) are built in."
            )
            .into());
        }
    };
    let wkt = format!(
        "PROJCS[\"WGS 84 / UTM zone {zone}{}\",GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\",SPHEROID[\"WGS 84\",6378137,298.257223563,AUTHORITY[\"EPSG\",\"7030\"]],AUTHORITY[\"EPSG\",\"6326\"]],PRIMEM[\"Greenwich\",0,AUTHORITY[\"EPSG\",\"8901\"]],UNIT[\"degree\",0.0174532925199433,AUTHORITY[\"EPSG\",\"9122\"]],AUTHORITY[\"EPSG\",\"4326\"]],PROJECTION[\"Transverse_Mercator\"],PARAMETER[\"latitude_of_origin\",0],PARAMETER[\"central_meridian\",{}],PARAMETER[\"scale_factor\",0.9996],PARAMETER[\"false_easting\",500000],PARAMETER[\"false_northing\",{}],UNIT[\"metre\",1,AUTHORITY[\"EPSG\",\"9001\"]],AXIS[\"Easting\",EAST],AXIS[\"Northing\",NORTH],AUTHORITY[\"EPSG\",\"{epsg}\"]]",
        if south { 'S' } else { 'N' },
        i64::from(zone) * 6 - 183,
        if south { 10_000_000 } else { 0 },
    );
    Ok((
        wkt,
        "WKT 1 for a WGS 84 / UTM zone, written from the zone number by this command.".into(),
    ))
}

#[derive(Serialize)]
struct SpeciesName {
    species_index: usize,
    taxon: String,
}

#[derive(Serialize)]
struct RasterManifest<'a> {
    format: &'static str,
    evidence: &'static str,
    scenario_sha256: &'a str,
    first_seed: u64,
    replicates: u32,
    origin: ProjectedOrigin,
    grid: Grid,
    crs_wkt_source: String,
    crs_wkt_sha256: String,
    raster_format: &'static str,
    row_order: &'static str,
    nodata_value: f64,
    nodata_meaning: &'static str,
    across_replicate_mean: &'static str,
    species_legend: Vec<SpeciesName>,
    not_exported: Vec<String>,
    files: Vec<FileEntry>,
}

#[derive(Serialize)]
struct SpeciesShare {
    species_index: usize,
    taxon: String,
    share: Stats,
}

#[derive(Serialize)]
struct DisturbanceStats {
    process: &'static str,
    cumulative_cells: Stats,
    cumulative_area_ha: Stats,
    cumulative_events: Stats,
}

#[derive(Serialize)]
struct YearSummary {
    year: u32,
    utc_s: i64,
    live_carbon_mg_c_ha: Stats,
    live_aboveground_carbon_mg_c_ha: Stats,
    stems_per_ha: Stats,
    dead_wood_mg_c_ha: Stats,
    litter_mg_c_ha: Stats,
    species_share_of_live_carbon: Vec<SpeciesShare>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    disturbance: Vec<DisturbanceStats>,
}

#[derive(Serialize)]
struct ReplicateRecord {
    seed: u64,
    scenario_sha256: String,
    opening_state_sha256: String,
    closing_state_sha256: String,
    closing_cell_state_sha256: String,
    carbon_residual_mol_c: f64,
    relative_carbon_residual: f64,
    water_residual_m3: f64,
    relative_water_residual: f64,
    closing: Observation,
}

#[derive(Serialize)]
struct RandomDraws {
    process: String,
    seed_field: String,
    draws: Vec<&'static str>,
    not_random: &'static str,
}

#[derive(Serialize)]
struct RasterSummary {
    files: usize,
    years: Vec<u32>,
    manifest: &'static str,
    manifest_sha256: String,
}

#[derive(Serialize)]
struct Report {
    #[serde(skip_serializing_if = "Option::is_none")]
    inventory_geojson: Option<Value>,
    format: &'static str,
    evidence: &'static str,
    scenario_sha256: String,
    processes: Vec<&'static str>,
    grid: Grid,
    cells: usize,
    area_ha: f64,
    start_utc_s: i64,
    years: u32,
    reporting_every_years: u32,
    first_seed: u64,
    replicates: u32,
    seed_fields_replaced: Vec<String>,
    opening_layout: &'static str,
    statistics: Value,
    units: Value,
    interval_covers: Vec<RandomDraws>,
    interval_does_not_cover: Vec<&'static str>,
    species: Vec<SpeciesName>,
    summary: Vec<YearSummary>,
    replicate_runs: Vec<ReplicateRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rasters: Option<RasterSummary>,
}

#[derive(Serialize)]
struct Timing {
    note: &'static str,
    replicate_wall_seconds: Vec<f64>,
    total_wall_seconds: f64,
    peak_rss_kib: Option<u64>,
}

#[derive(Serialize)]
struct Output<'a> {
    number_classes: Value,
    #[serde(flatten)]
    report: &'a Report,
    /// SHA-256 of the report above as compact JSON. Timing is not part of it.
    results_sha256: String,
    timing: Timing,
}

/// The parts of each declared process that read its seed, from the engine source.
fn random_draws(base: &Value, procedural: bool) -> Vec<RandomDraws> {
    let model = base["cohort_landscape"]["model"]
        .as_str()
        .unwrap_or("cohort landscape clock");
    let mut clock = Vec::new();
    if procedural {
        clock.push("Opening layout: the soil class and the opening community of every cell are drawn from the declared weights, so replicates start from different maps with the same expected composition.");
    }
    let locations = base["cohort_landscape"]["inventory_plots"]
        .as_array()
        .is_some_and(|v| !v.is_empty());
    if base["cohort_landscape"]["gap_fraction"]
        .as_f64()
        .is_some_and(|f| f > 0.)
    {
        clock.push("A binomial draw counts seeds reaching sunlit microsites when cell light is below the threshold.");
    }
    if base["cohort_landscape"]["binomial_mortality"] == true {
        clock.push("Deaths are a binomial draw per cohort under the scenario mortality rate.");
    } else {
        clock.push("Mortality rounding: a cohort's expected deaths in a tick are computed without a draw; one draw per cohort and tick decides whether the fractional part kills one more stem.");
    }
    if !locations {
        clock.push("Dispersal direction: a cohort's whole seed packet of a tick lands in one cell, drawn uniformly from the square of its dispersal radius. Offsets beyond the edge land in the edge cell.");
    }
    let mut out = vec![RandomDraws {
        process: model.to_owned(),
        seed_field: "cohort_landscape.seed".into(),
        draws: clock,
        not_random: "Light, water, growth, turnover, decay and seed production given the current state.",
    }];
    for d in &DISTURBANCES {
        if base
            .get(d.block)
            .and_then(|v| v.get("model"))
            .and_then(Value::as_str)
            != Some(d.id)
        {
            continue;
        }
        let (mut draws, not_random): (Vec<&'static str>, &'static str) = match d.id {
            LANDSCAPE_FIRE_MODEL => (
                vec![
                    "Number of ignitions in a tick (Poisson scaled by landscape area in hectares; exact Knuth <= 30, normal draw > 30).",
                    "Ignition cell (uniform over all cells).",
                    "Target size of each fire (exponential around mean_fire_cells, capped at max_fire_cells).",
                    "Spread into each neighbouring cell (probability from fuel and soil wetness).",
                    "Fire deaths per cohort (Binomial(stems, p_mort)).",
                ],
                "Severity (from fuel and soil wetness), combustion fractions and prescribed burns.",
            ),
            LANDSCAPE_WIND_MODEL => (
                vec![
                    "Number of storms in a tick (Poisson scaled by landscape area in hectares; exact Knuth <= 30, normal draw > 30).",
                    "Origin cell (uniform over all cells).",
                    "Target size of each storm (exponential around mean_event_cells, capped at max_event_cells).",
                    "Severity class of each storm (uniform between min_severity and max_severity).",
                    "Spread into each neighbouring cell (probability from alignment with the wind).",
                    "Blowdown deaths per cohort (Binomial(stems, p_mort)).",
                ],
                "The wind direction (read from the forcing) and prescribed storms.",
            ),
            _ => (
                vec!["Rounding of the cut to whole stems, per cohort."],
                "Which stands are entered: ranking, area budget, adjacency, re-entry and replanting follow the state without a draw.",
            ),
        };
        if locations {
            draws.retain(|s| !s.starts_with("Spread") && !s.starts_with("Target size"));
        }
        out.push(RandomDraws {
            process: d.id.to_owned(),
            seed_field: format!("{}.seed", d.block),
            draws,
            not_random,
        });
    }
    out
}

fn open(base: &Value, seed: u64) -> Result<Run> {
    let mut scenario = base.clone();
    for block in SEEDED_BLOCKS {
        if let Some(object) = scenario.get_mut(block).and_then(Value::as_object_mut) {
            object.insert("seed".into(), seed.into());
        }
    }
    Ok(Run::from_json(&serde_json::to_vec(&scenario)?)?)
}

fn create_empty_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    if std::fs::read_dir(dir)?.next().is_some() {
        return Err(format!(
            "{} is not empty. Give --out a new or empty directory, so the manifest lists every file in it.",
            dir.display()
        )
        .into());
    }
    Ok(())
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    use std::io::Write;
    let opts = parse_args(args)?;
    let bytes = crate::read_scenario(&opts.scenario)?;
    let (report, timing) = replicate(&bytes, &opts)?;
    let mut indexed = serde_json::to_value(&report)?;
    indexed["timing"] = serde_json::to_value(&timing)?;
    let output = Output {
        number_classes: ecosim::claim::number_classes(
            &indexed,
            ecosim::claim::ClaimClass::Computed,
        ),
        results_sha256: checksum(&serde_json::to_vec(&report)?),
        report: &report,
        timing,
    };
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    serde_json::to_writer_pretty(&mut out, &output)?;
    writeln!(out)?;
    out.flush()?;
    eprintln!(
        "landscape-replicates: {} replicates x {} cells x {} yr | total={:.1} s",
        report.replicates, report.cells, report.years, output.timing.total_wall_seconds
    );
    Ok(())
}

fn replicate(bytes: &[u8], opts: &Options) -> Result<(Report, Timing)> {
    let t_total = Instant::now();
    let base: Value = serde_json::from_slice(bytes)?;
    if !base["cohort_landscape"].is_object() {
        return Err("the scenario has no cohort_landscape block".into());
    }
    let locations = base["cohort_landscape"]["inventory_plots"]
        .as_array()
        .filter(|v| !v.is_empty());
    if locations.is_some() && opts.out.is_some() {
        return Err(
            "independent plots use inventory_geojson in the report, omit raster options".into(),
        );
    }
    let procedural = base["cohort_landscape"]["layout"]["kind"] == "procedural";
    let scenario_sha256 = checksum(bytes);

    let t_first = Instant::now();
    let mut next_run = Some(open(&base, opts.first_seed)?);
    let plan = plan(&base, next_run.as_ref().expect("first replicate"), opts)?;
    let processes: Vec<&'static str> = next_run
        .as_ref()
        .expect("first replicate")
        .process_descriptors()
        .iter()
        .map(|d| d.id)
        .collect();

    // Georeference and output directory are settled before any replicate is advanced.
    let georeference = match &opts.out {
        None => None,
        Some(dir) => {
            let origin = ProjectedOrigin {
                epsg: opts.epsg.ok_or("--epsg")?,
                west_m: opts.west_m.ok_or("--west")?,
                south_m: opts.south_m.ok_or("--south")?,
            };
            origin.validate(&plan.grid)?;
            let (wkt, wkt_source) = projection_wkt(origin.epsg, opts.prj.as_deref())?;
            create_empty_dir(dir)?;
            Some((dir.as_path(), origin, wkt, wkt_source))
        }
    };
    let stands = match &georeference {
        Some(_) => stand_ids(&base, &plan.grid)?,
        None => None,
    };
    let mut writer = georeference
        .as_ref()
        .map(|(dir, origin, wkt, _)| RasterWriter {
            dir,
            grid: plan.grid.clone(),
            origin: *origin,
            wkt,
            replicates: opts.seeds,
            species_rasters: opts.species_rasters,
            start: plan.start,
            files: Vec::new(),
        });
    let mut means: Vec<MeanLayers> = plan
        .raster_years
        .iter()
        .map(|_| MeanLayers::new(&plan))
        .collect();

    // `observations[year][replicate]`.
    let mut observations: Vec<Vec<Observation>> =
        vec![Vec::with_capacity(opts.seeds as usize); plan.report_years.len()];
    let mut replicate_runs = Vec::with_capacity(opts.seeds as usize);
    let mut wall = Vec::with_capacity(opts.seeds as usize);

    let mut totals = locations.map(|v| vec![0.; v.len()]);
    for index in 0..opts.seeds {
        let seed = opts.first_seed + u64::from(index);
        let t_replicate = if index == 0 { t_first } else { Instant::now() };
        let mut run = match next_run.take() {
            Some(first) => first,
            None => open(&base, seed)?,
        };
        let opening_state_sha256 = run.state().hash()?;
        for (slot, &year) in plan.report_years.iter().enumerate() {
            let state = run.seek(plan.tick(year))?;
            observations[slot].push(observe(state, &plan)?);
            if year == plan.years
                && let Some(sum) = &mut totals
            {
                for (v, c) in sum
                    .iter_mut()
                    .zip(layers(landscape(state)?, &plan).above_mg_c_ha)
                {
                    *v += c;
                }
            }
            let Some(raster_slot) = plan.raster_years.iter().position(|&y| y == year) else {
                continue;
            };
            let values = layers(landscape(state)?, &plan);
            means[raster_slot].add(&values);
            if index == 0
                && let Some(writer) = writer.as_mut()
            {
                let oldest: Vec<Option<f64>> = values
                    .oldest_years
                    .iter()
                    .map(|age| age.map(f64::from))
                    .collect();
                writer.write_set(
                    &plan,
                    year,
                    Some(seed),
                    &CellSet {
                        above: &values.above_mg_c_ha,
                        species: &values.species_mg_c_ha,
                        oldest: &oldest,
                    },
                )?;
                if let Some(stands) = &stands {
                    writer.write(
                        &Layer {
                            variable: "years since the cell's stand was last entered for harvest",
                            units: "years",
                            stem: "years_since_harvest".into(),
                            categorical: false,
                            species: None,
                        },
                        year,
                        Some(seed),
                        &years_since_harvest(state, stands, year)?,
                    )?;
                }
            }
        }
        let closing = run.state();
        let budget = &closing.budget;
        let carbon_scale =
            1.0 + closing.stored_carbon_mol().abs() + budget.assimilation_mol_c.abs();
        let water_scale = 1.0 + closing.total_soil_water_m3().abs() + budget.rain_m3.abs();
        replicate_runs.push(ReplicateRecord {
            seed,
            scenario_sha256: run.input_hash().to_owned(),
            opening_state_sha256,
            closing_state_sha256: closing.hash()?,
            closing_cell_state_sha256: landscape(closing)?.cell_state_sha256.clone(),
            carbon_residual_mol_c: budget.carbon_residual_mol_c,
            relative_carbon_residual: budget.carbon_residual_mol_c.abs() / carbon_scale,
            water_residual_m3: budget.water_residual_m3,
            relative_water_residual: budget.water_residual_m3.abs() / water_scale,
            closing: observations[plan.report_years.len() - 1][index as usize].clone(),
        });
        wall.push(t_replicate.elapsed().as_secs_f64());
    }

    let n = f64::from(opts.seeds);
    if let Some(writer) = writer.as_mut() {
        for (mean, &year) in means.iter().zip(&plan.raster_years) {
            let above: Vec<f64> = mean.above.iter().map(|sum| sum / n).collect();
            let species: Vec<Vec<f64>> = mean
                .species
                .iter()
                .map(|sums| sums.iter().map(|sum| sum / n).collect())
                .collect();
            let oldest: Vec<Option<f64>> = mean
                .age_sum
                .iter()
                .zip(&mean.age_n)
                .map(|(sum, &count)| (count > 0).then(|| sum / f64::from(count)))
                .collect();
            writer.write_set(
                &plan,
                year,
                None,
                &CellSet {
                    above: &above,
                    species: &species,
                    oldest: &oldest,
                },
            )?;
        }
    }

    let species_names = || -> Vec<SpeciesName> {
        plan.taxa
            .iter()
            .enumerate()
            .map(|(species_index, taxon)| SpeciesName {
                species_index,
                taxon: taxon.clone(),
            })
            .collect()
    };

    let rasters = match (writer, &georeference) {
        (Some(writer), Some((dir, origin, wkt, wkt_source))) => {
            let mut not_exported = vec![
                "Time since the last fire: landscape-fire keeps landscape counters only, not which cells burned.".to_owned(),
                "Time since the last windstorm: landscape-wind keeps landscape counters only, not which cells were hit.".to_owned(),
            ];
            if stands.is_none() {
                not_exported.push(
                    "Time since the last harvest: the scenario declares no harvest process."
                        .to_owned(),
                );
            }
            let manifest = RasterManifest {
                format: RASTER_FORMAT,
                evidence: "Capability output of a model run. Nothing here was compared with field data.",
                scenario_sha256: &scenario_sha256,
                first_seed: opts.first_seed,
                replicates: opts.seeds,
                origin: *origin,
                grid: plan.grid.clone(),
                crs_wkt_source: wkt_source.clone(),
                crs_wkt_sha256: checksum(wkt.as_bytes()),
                raster_format: "Esri ASCII grid (.asc) with the coordinate system as WKT in a .prj file of the same name. xllcorner and yllcorner are the outer south-west corner of the grid in metres.",
                row_order: "The first data row of a file is the northern row and values run west to east. Engine cell k sits in column k mod ncols and in row k div ncols counted from the south, so file row r (from zero at the top) holds engine row nrows - 1 - r.",
                nodata_value: NODATA,
                nodata_meaning: "Species and age rasters: the cell holds no cohort (for a mean: in no replicate). Years since harvest: the cell's stand was never entered. Carbon rasters have no missing cells; an empty cell is 0.",
                across_replicate_mean: "Cell by cell over all replicates. With a procedural opening layout every replicate starts from a different map, so a mean raster tends to the landscape average in every cell. The species raster of the mean is the species with the most carbon in the mean, not the most frequent winner.",
                species_legend: species_names(),
                not_exported,
                files: writer.files,
            };
            let mut text = serde_json::to_string_pretty(&manifest)?;
            text.push('\n');
            std::fs::write(dir.join("manifest.json"), &text)?;
            Some(RasterSummary {
                files: manifest.files.len(),
                years: plan.raster_years.clone(),
                manifest: "manifest.json",
                manifest_sha256: checksum(text.as_bytes()),
            })
        }
        _ => None,
    };

    let column = |slot: usize, value: &dyn Fn(&Observation) -> f64| -> Stats {
        stats(&observations[slot].iter().map(value).collect::<Vec<_>>())
    };
    let summary = plan
        .report_years
        .iter()
        .enumerate()
        .map(|(slot, &year)| YearSummary {
            year,
            utc_s: plan.tick(year).0,
            live_carbon_mg_c_ha: column(slot, &|o| o.live_carbon_mg_c_ha),
            live_aboveground_carbon_mg_c_ha: column(slot, &|o| o.live_aboveground_carbon_mg_c_ha),
            stems_per_ha: column(slot, &|o| o.stems_per_ha),
            dead_wood_mg_c_ha: column(slot, &|o| o.dead_wood_mg_c_ha),
            litter_mg_c_ha: column(slot, &|o| o.litter_mg_c_ha),
            species_share_of_live_carbon: plan
                .taxa
                .iter()
                .enumerate()
                .map(|(species_index, taxon)| SpeciesShare {
                    species_index,
                    taxon: taxon.clone(),
                    share: column(slot, &|o| o.species_share_of_live_carbon[species_index]),
                })
                .collect(),
            disturbance: plan
                .declared
                .iter()
                .enumerate()
                .map(|(i, d)| DisturbanceStats {
                    process: d.id,
                    cumulative_cells: column(slot, &|o| o.disturbance[i].cells as f64),
                    cumulative_area_ha: column(slot, &|o| {
                        o.disturbance[i].cells as f64 * plan.cell_area_ha
                    }),
                    cumulative_events: column(slot, &|o| o.disturbance[i].events as f64),
                })
                .collect(),
        })
        .collect();

    let mut units = serde_json::json!({
        "live_carbon_mg_c_ha": "Leaf, wood, root and reserve carbon of all cohorts, per hectare of the whole grid.",
        "live_aboveground_carbon_mg_c_ha": "Wood and leaf carbon of all cohorts. The cohort model keeps roots in a separate pool.",
        "stems_per_ha": "Living stems of all cohorts, including recruits of age zero.",
        "dead_wood_mg_c_ha": "The model's dead wood pool, which also receives dead roots and fine-root turnover.",
        "litter_mg_c_ha": "The model's litter pool: shed and dead leaves, reserves of dead stems and seeds that did not establish.",
        "species_share_of_live_carbon": "A species' live carbon divided by the landscape's, between 0 and 1. Zero for every species if nothing is alive.",
        "carbon": "1 mol C = 12.011 g",
        "year": "365-day years after the start of the forcing, as on the engine's clocks.",
    });
    if !plan.declared.is_empty() {
        let events: Vec<String> = plan
            .declared
            .iter()
            .map(|d| format!("{}: {}", d.id, d.events_meaning))
            .collect();
        units["disturbance"] = serde_json::json!({
            "cumulative_cells": "Cells affected since the start, from the process receipt. A cell affected in several ticks counts each time.",
            "cumulative_area_ha": "cumulative_cells times the area of one cell.",
            "cumulative_events": events,
        });
    }

    let inventory_geojson=locations.zip(totals).map(|(points,sums)|serde_json::json!({
        "type":"FeatureCollection","features":points.iter().zip(sums).map(|(p,s)|serde_json::json!({
            "type":"Feature","geometry":{"type":"Point","coordinates":[p["longitude_deg"],p["latitude_deg"]]},
            "properties":{"plot_id":p["plot_id"],"year":plan.years,"mean_aboveground_mg_c_ha":s/n,"class":"calibrated"}
        })).collect::<Vec<_>>()
    }));
    let report = Report {
        inventory_geojson,
        format: FORMAT,
        evidence: "Capability output of a model run. Nothing here was compared with field data.",
        scenario_sha256,
        processes,
        grid: plan.grid.clone(),
        cells: plan.cells,
        area_ha: plan.area_ha,
        start_utc_s: plan.start.0,
        years: plan.years,
        reporting_every_years: plan.every_years,
        first_seed: opts.first_seed,
        replicates: opts.seeds,
        seed_fields_replaced: SEEDED_BLOCKS
            .iter()
            .filter(|block| base[**block].is_object())
            .map(|block| format!("{block}.seed"))
            .collect(),
        opening_layout: if locations.is_some() {
            "Independent inventory samples at public fuzzed coordinates. Grid indices give storage order only."
        } else if procedural {
            "procedural: drawn again for every seed"
        } else {
            "explicit: identical in every replicate"
        },
        statistics: serde_json::json!({
            "across": "replicates, one value per replicate for the whole landscape",
            "meaning": "The spread between runs of one scenario that differ only in their random draws. It is not a confidence interval for a real landscape.",
            "sd": "sample standard deviation (divisor n - 1); null with one replicate",
            "percentiles": "p05, p50 and p95 by linear interpolation between order statistics at rank (n - 1) p counted from zero (Hyndman and Fan type 7, the default of R and NumPy). With 21 replicates or fewer, p05 lies between the two lowest values and p95 between the two highest.",
            "replicate_seeds": "first_seed, first_seed + 1, ... Every replaced seed field gets the same value; each process mixes its own name into its draws, so their streams differ.",
        }),
        units,
        interval_covers: random_draws(&base, procedural),
        interval_does_not_cover: vec![
            "Parameter uncertainty: species traits, soil classes and disturbance coefficients are the scenario's fixed values in every replicate.",
            "Weather: every replicate reads the same forcing series.",
            "Errors in the model's equations.",
            "Uncertainty in an explicit opening inventory.",
            "Draws of the sub-daily plant model, if the scenario also has site plants: those seeds are not replaced.",
        ],
        species: species_names(),
        summary,
        replicate_runs,
        rasters,
    };
    let timing = Timing {
        note: "Wall time differs between runs and is not part of results_sha256. The first replicate includes writing its rasters.",
        replicate_wall_seconds: wall,
        total_wall_seconds: t_total.elapsed().as_secs_f64(),
        peak_rss_kib: crate::process_peak_rss_kib(),
    };
    Ok((report, timing))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecosim::Metres;

    #[test]
    fn percentiles_interpolate_between_order_statistics() {
        let s = stats(&[4.0, 1.0, 3.0, 2.0, 5.0]);
        assert_eq!((s.n, s.min, s.max, s.mean, s.p50), (5, 1.0, 5.0, 3.0, 3.0));
        assert!((s.p05 - 1.2).abs() < 1e-12 && (s.p95 - 4.8).abs() < 1e-12);
        assert!((s.sd.unwrap() - 2.5_f64.sqrt()).abs() < 1e-12);
        let one = stats(&[7.5]);
        assert_eq!((one.mean, one.p05, one.p95, one.sd), (7.5, 7.5, 7.5, None));
        // Equal values: the mean must not leave [min, max] by rounding.
        let same = stats(&[0.1; 7]);
        assert!(same.min <= same.mean && same.mean <= same.max);
    }

    #[test]
    fn ascii_grid_puts_the_northern_engine_row_first() {
        let grid = Grid {
            columns: 3,
            rows: 2,
            width_m: Metres(100.0),
        };
        let origin = ProjectedOrigin {
            epsg: 32722,
            west_m: 480_000.0,
            south_m: 7_420_000.0,
        };
        // Engine cells 0..3 are the southern row, 3..6 the northern row.
        let values = [Some(0.0), Some(1.0), Some(2.0), Some(3.5), None, Some(5.0)];
        assert_eq!(
            ascii_grid(&grid, &origin, &values),
            "ncols 3\nnrows 2\nxllcorner 480000\nyllcorner 7420000\ncellsize 100\nNODATA_value -9999\n3.5 -9999 5\n0 1 2\n"
        );
    }

    #[test]
    fn utm_wkt_is_built_in_and_other_codes_need_a_file() {
        let (wkt, _) = projection_wkt(32722, None).unwrap();
        assert!(wkt.starts_with("PROJCS[\"WGS 84 / UTM zone 22S\""));
        assert!(wkt.contains("PARAMETER[\"central_meridian\",-51]"));
        assert!(wkt.contains("PARAMETER[\"false_northing\",10000000]"));
        let (north, _) = projection_wkt(32616, None).unwrap();
        assert!(north.contains("zone 16N") && north.contains("\"central_meridian\",-87]"));
        assert!(north.contains("PARAMETER[\"false_northing\",0]"));
        assert!(projection_wkt(26916, None).is_err());
    }

    #[test]
    fn block_stands_follow_the_engine_numbering() {
        let grid = Grid {
            columns: 5,
            rows: 4,
            width_m: Metres(100.0),
        };
        let base = serde_json::json!({"landscape_harvest": {"stand_map": {
            "kind": "blocks", "stand_width_cells": 2, "stand_height_cells": 2}}});
        let ids = stand_ids(&base, &grid).unwrap().unwrap();
        assert_eq!(
            ids,
            [1, 1, 2, 2, 3, 1, 1, 2, 2, 3, 4, 4, 5, 5, 6, 4, 4, 5, 5, 6]
        );
        assert!(stand_ids(&serde_json::json!({}), &grid).unwrap().is_none());
    }

    #[test]
    fn rasters_are_refused_without_a_georeference() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(parse_args(&args(&["s.json", "--seeds", "3"])).is_ok());
        assert!(parse_args(&args(&["s.json", "--seeds", "3", "--out", "d"])).is_err());
        assert!(
            parse_args(&args(&[
                "s.json", "--seeds", "3", "--out", "d", "--epsg", "32722", "--west", "0"
            ]))
            .is_err()
        );
        assert!(parse_args(&args(&["s.json", "--seeds", "0"])).is_err());
        assert!(parse_args(&args(&["s.json", "--seeds", "3", "--epsg", "32722"])).is_err());
    }
}

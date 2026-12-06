//! Membership at two committed censuses on a fixed forest grid.
use super::*;
use crate::Grid;

#[derive(Clone, Debug, Default, Serialize)]
pub struct TurnoverCounts {
    pub opening: u64,
    pub retained: u64,
    pub crossed_above: u64,
    pub crossed_below: u64,
    pub newly_present: u64,
    pub no_longer_present: u64,
    pub closing: u64,
}

impl TurnoverCounts {
    fn observe(&mut self, before: Option<&Plant>, after: Option<&Plant>, min_height_m: f64) {
        let count = |p: Option<&Plant>| p.map_or(0, |p| u64::from(p.stems()));
        let qualifies = |p: Option<&Plant>| p.is_some_and(|p| p.height_m >= min_height_m);
        let (n, m) = (count(before), count(after));
        let common = n.min(m);
        let (was, is) = (qualifies(before), qualifies(after));
        if was {
            self.opening += n;
            self.no_longer_present += n - common;
        }
        if is {
            self.closing += m;
            self.newly_present += m - common;
        }
        match (was, is) {
            (true, true) => self.retained += common,
            (true, false) => self.crossed_below += common,
            (false, true) => self.crossed_above += common,
            _ => {}
        }
    }
}

#[derive(Debug, Serialize)]
pub struct TurnoverRow {
    pub cell: CellId,
    pub ecoregion: Option<u32>,
    pub taxon: Option<String>,
    pub counts: TurnoverCounts,
}

#[derive(Debug, Serialize)]
pub struct CommunityTurnover {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projected_origin: Option<crate::forest_map::ProjectedOrigin>,
    pub format: &'static str,
    pub start: Tick,
    pub end: Tick,
    pub minimum_height_m: f64,
    pub grid: Grid,
    pub totals: TurnoverCounts,
    pub rows: Vec<TurnoverRow>,
    pub scenario_sha256: String,
    pub manifest_sha256: String,
    pub opening_state_sha256: String,
    pub closing_state_sha256: String,
    pub report_code_sha256: String,
}

impl Run {
    pub fn community_turnover(
        &self,
        start: Tick,
        end: Tick,
        minimum_height_m: f64,
    ) -> Result<CommunityTurnover> {
        self.community_turnover_interruptible(start, end, minimum_height_m, || false)
    }
    pub fn community_turnover_interruptible(
        &self,
        start: Tick,
        end: Tick,
        minimum_height_m: f64,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<CommunityTurnover> {
        if start >= end
            || end > self.state().at
            || !minimum_height_m.is_finite()
            || minimum_height_m < 0.
        {
            return Err(Error::Invalid(
                "turnover needs a covered interval and nonnegative minimum height",
            ));
        }
        let mut run = self.clone();
        run.seek_interruptible(start, &mut cancelled)?;
        let first = run.snapshot();
        let last = run.seek_interruptible(end, &mut cancelled)?;
        let grid = self.community_grid();
        let observed = self.inventory_taxa();
        let mut groups = BTreeMap::new();
        let mut totals = TurnoverCounts::default();
        let mut observe =
            |p: &Plant, before: Option<&Plant>, after: Option<&Plant>| -> Result<()> {
                if cancelled() {
                    return Err(Error::Cancelled);
                }
                if !before
                    .into_iter()
                    .chain(after)
                    .any(|p| p.height_m >= minimum_height_m)
                {
                    return Ok(());
                }
                let cell = grid
                    .locate(Metres(p.east_m), Metres(p.north_m))
                    .ok_or(Error::Invalid("plant outside turnover census grid"))?;
                let taxon = p.census_taxon(&observed).map(str::to_owned);
                groups
                    .entry((cell.0, taxon))
                    .or_insert_with(TurnoverCounts::default)
                    .observe(before, after, minimum_height_m);
                totals.observe(before, after, minimum_height_m);
                Ok(())
            };
        // Class IDs are permanent on one branch. Within an existing ID, stems can only leave.
        for p in &first.plants {
            let after = last
                .plants
                .binary_search_by_key(&p.id, |p| p.id)
                .ok()
                .map(|i| &last.plants[i]);
            observe(p, Some(p), after)?;
        }
        for p in &last.plants {
            if first.plants.binary_search_by_key(&p.id, |p| p.id).is_err() {
                observe(p, None, Some(p))?;
            }
        }
        let rows = groups
            .into_iter()
            .map(|((id, taxon), counts)| {
                let cell = CellId(id);
                TurnoverRow {
                    cell,
                    ecoregion: self
                        .world
                        .scenario
                        .forest_domain
                        .as_ref()
                        .map(|d| d.code(cell)),
                    taxon,
                    counts,
                }
            })
            .collect();
        Ok(CommunityTurnover {
            projected_origin: self.forest_projected_origin(),
            format: "forest-community-turnover",
            start,
            end,
            minimum_height_m,
            grid: grid.clone(),
            totals,
            rows,
            scenario_sha256: self.input_hash().into(),
            manifest_sha256: self.manifest_hash()?,
            opening_state_sha256: first.hash()?,
            closing_state_sha256: last.hash()?,
            report_code_sha256: checksum(include_bytes!("turnover.rs")),
        })
    }
}

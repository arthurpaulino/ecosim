//! Differences of committed stocks and cumulative boundary fluxes.
use super::*;

#[derive(Debug, Serialize)]
pub struct BalanceLine {
    pub first: f64,
    pub second: f64,
    pub difference: f64,
}

type Lines = BTreeMap<&'static str, BalanceLine>;

#[derive(Debug, Serialize)]
pub struct MassBalance {
    pub stocks: Lines,
    pub inputs: Lines,
    pub outputs: Lines,
    /// Cumulative transfers recorded within the plot, excluded from the external balance.
    pub internal_transfers: Lines,
    /// Stock change minus net external input, in the same unit as the rows.
    pub residual: f64,
}

impl MassBalance {
    fn new(
        stocks: Lines,
        inputs: Lines,
        outputs: Lines,
        internal_transfers: Lines,
    ) -> Result<Self> {
        let sum = |rows: &Lines| rows.values().map(|r| r.difference).sum::<f64>();
        let residual = sum(&stocks) - sum(&inputs) + sum(&outputs);
        if !residual.is_finite() {
            return Err(Error::Invalid("nonfinite mass balance"));
        }
        Ok(Self {
            stocks,
            inputs,
            outputs,
            internal_transfers,
            residual,
        })
    }
}

#[derive(Debug, Serialize)]
pub struct PlotBalances {
    pub water_m3: MassBalance,
    pub carbon_mol_c: MassBalance,
    /// Whole modeled seeds. Establishment moves a seed out of this inventory.
    pub seed_count: Option<MassBalance>,
    pub living_stems: MassBalance,
    pub tracked_nitrogen_mg: Option<MassBalance>,
    /// Breakdown of selective recovery already included in external carbon and nitrogen outputs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovered_material: Option<BTreeMap<&'static str, BalanceLine>>,
}

impl PlotBalances {
    pub fn code_hash() -> String {
        checksum(include_bytes!("balance.rs"))
    }

    /// Callers establish a common origin. A time interval and a pair of management
    /// branches then share the same signed accounting identity.
    pub(crate) fn between(first: &State, second: &State) -> Result<Self> {
        let line = |read: fn(&State) -> f64| {
            let first = read(first);
            let second = read(second);
            BalanceLine {
                first,
                second,
                difference: second - first,
            }
        };
        let wet = first.budget.wet_weather.is_some() || second.budget.wet_weather.is_some();
        let mut stocks = Lines::from([("soil", line(|s| s.total_soil_water_m3()))]);
        if wet {
            stocks.insert("intercepted_rain", line(|s| s.budget.retained_rain_m3()));
        }
        let water_m3 = MassBalance::new(
            stocks,
            Lines::from([
                ("rain", line(|s| s.budget.rain_m3)),
                ("irrigation", line(|s| s.budget.irrigation_m3)),
            ]),
            {
                let mut outputs = Lines::from([
                    ("transpiration", line(|s| s.budget.transpiration_m3)),
                    (
                        "soil_evaporation",
                        line(|s| s.budget.soil_evaporation_m3.unwrap_or(0.)),
                    ),
                    ("drainage", line(|s| s.budget.drainage_m3)),
                    (
                        "roof_export",
                        line(|s| s.budget.roof_water.as_ref().map_or(0., |b| b.exported_m3)),
                    ),
                    (
                        "unadmitted_rain",
                        line(|s| {
                            s.budget
                                .surface_water
                                .as_ref()
                                .map_or(0., |b| b.unadmitted_rain_m3)
                        }),
                    ),
                    (
                        "unresolved_drydown",
                        line(|s| {
                            s.budget
                                .surface_water
                                .as_ref()
                                .map_or(0., |b| b.unresolved_drydown_m3)
                        }),
                    ),
                ]);
                if wet {
                    outputs.insert(
                        "canopy_evaporation",
                        line(|s| s.budget.canopy_evaporation_m3()),
                    );
                }
                outputs
            },
            Lines::from([(
                "roof_runon",
                line(|s| s.budget.roof_water.as_ref().map_or(0., |b| b.runon_m3)),
            )]),
        )?;
        let crossed_inactive = first.seed_budget.to_inactive_land.is_some()
            || second.seed_budget.to_inactive_land.is_some();
        let with_inactive = |mut outputs: Lines, read: fn(&State) -> f64| {
            if crossed_inactive {
                outputs.insert("seeds_to_inactive_land", line(read));
            }
            outputs
        };
        let mut carbon_stocks = Lines::from([
            (
                "living_plants",
                line(|s| {
                    s.plants
                        .iter()
                        .map(|p| p.structural_mol_c + p.reserve_mol_c)
                        .sum()
                }),
            ),
            (
                "seeds",
                line(|s| {
                    s.seed_lots
                        .values()
                        .map(|l| f64::from(l.count) * l.mol_c_per_seed)
                        .sum()
                }),
            ),
            (
                "surface_residue",
                line(|s| s.surface_pools().map(|p| p.residue_mol_c).sum()),
            ),
            (
                "dead_wood_and_roots",
                line(|s| {
                    s.surface_pools()
                        .filter_map(|p| p.dead_tissues.as_ref())
                        .map(|p| p.wood_mol_c + p.roots_mol_c)
                        .sum()
                }),
            ),
            (
                "leaf_litter",
                line(|s| {
                    s.surface_pools()
                        .filter_map(|p| p.leaf_litter.as_ref())
                        .map(|l| l.remaining_mol_c)
                        .sum()
                }),
            ),
            (
                "unresolved_leaf_litter",
                line(|s| {
                    s.surface_pools()
                        .filter_map(|p| p.leaf_litter.as_ref())
                        .map(|l| l.unresolved_mol_c)
                        .sum()
                }),
            ),
        ]);
        let has_topsoil = first
            .surface_pools()
            .chain(second.surface_pools())
            .any(|p| p.active_topsoil.is_some());
        if has_topsoil {
            carbon_stocks.insert(
                "active_topsoil",
                line(|s| {
                    s.surface_pools()
                        .filter_map(|p| p.active_topsoil.as_ref())
                        .map(|p| p.active_mol_c)
                        .sum()
                }),
            );
        }
        if first.cohort_landscape.is_some() || second.cohort_landscape.is_some() {
            carbon_stocks.insert(
                "landscape_cohorts",
                line(|s| {
                    s.cohort_landscape
                        .as_ref()
                        .map_or(0., |l| l.total_live_carbon_mol_c)
                }),
            );
            carbon_stocks.insert(
                "landscape_litter",
                line(|s| {
                    s.cohort_landscape
                        .as_ref()
                        .map_or(0., |l| l.total_litter_mol_c)
                }),
            );
            carbon_stocks.insert(
                "landscape_dead_wood",
                line(|s| {
                    s.cohort_landscape
                        .as_ref()
                        .map_or(0., |l| l.total_dead_wood_mol_c)
                }),
            );
        }
        if first.groundcover.is_some() || second.groundcover.is_some() {
            carbon_stocks.insert(
                "groundcover_sward",
                line(|s| {
                    s.groundcover
                        .as_ref()
                        .map_or(0., |g| g.total_biomass_mol_c())
                }),
            );
            carbon_stocks.insert(
                "surface_mulch",
                line(|s| s.groundcover.as_ref().map_or(0., |g| g.total_mulch_mol_c())),
            );
        }
        let carbon_mol_c = MassBalance::new(
            carbon_stocks,
            Lines::from([
                ("assimilation", line(|s| s.budget.assimilation_mol_c)),
                ("imported", line(|s| s.budget.imported_mol_c)),
            ]),
            with_inactive(
                Lines::from([
                    ("respiration", line(|s| s.budget.respiration_mol_c)),
                    ("harvest", line(|s| s.budget.harvest_mol_c)),
                    ("dispersed_off_site", line(|s| s.seed_budget.exported_mol_c)),
                ]),
                |s| {
                    s.seed_budget
                        .to_inactive_land
                        .as_ref()
                        .map_or(0., |e| e.mol_c)
                },
            ),
            Lines::new(),
        )?;
        let living_stems = MassBalance::new(
            Lines::from([("live_stems", line(|s| s.total_living_stems() as f64))]),
            Lines::from([
                ("transplanted", line(|s| s.stem_flows.transplanted as f64)),
                (
                    "managed_establishment",
                    line(|s| (s.seed_budget.established - s.stem_flows.naturally_recruited) as f64),
                ),
                (
                    "natural_recruitment",
                    line(|s| s.stem_flows.naturally_recruited as f64),
                ),
            ]),
            Lines::from([
                ("census_deaths", line(|s| s.stem_flows.census_deaths as f64)),
                (
                    "felled_for_recovery",
                    line(|s| s.stem_flows.felled_for_recovery as f64),
                ),
                (
                    "removed_off_site",
                    line(|s| s.stem_flows.removed_off_site as f64),
                ),
                (
                    "removed_on_site",
                    line(|s| s.stem_flows.removed_on_site as f64),
                ),
            ]),
            Lines::new(),
        )?;
        // Counts fit exactly in binary64: sowings, crops and transport occasions
        // have bounded schedule lengths, and each occasion handles at most u32::MAX.
        let seed_count = if first.seed_budget.empty() && second.seed_budget.empty() {
            None
        } else {
            Some(MassBalance::new(
                Lines::from([
                    ("sown_origin", line(|s| s.seeds_in_stock(false) as f64)),
                    ("maternal_origin", line(|s| s.seeds_in_stock(true) as f64)),
                ]),
                Lines::from([
                    ("sown", line(|s| s.seed_budget.sown as f64)),
                    ("produced", line(|s| s.seed_budget.produced as f64)),
                ]),
                with_inactive(
                    Lines::from([
                        ("established", line(|s| s.seed_budget.established as f64)),
                        ("collected", line(|s| s.seed_budget.collected as f64)),
                        ("failed_to_litter", line(|s| s.seed_budget.failed as f64)),
                        (
                            "dispersed_off_site",
                            line(|s| s.seed_budget.exported as f64),
                        ),
                    ]),
                    |s| {
                        s.seed_budget
                            .to_inactive_land
                            .as_ref()
                            .map_or(0, |e| e.count) as f64
                    },
                ),
                Lines::from([(
                    "on_site_landings",
                    line(|s| {
                        (s.seed_budget.dispersed
                            - s.seed_budget.exported
                            - s.seed_budget
                                .to_inactive_land
                                .as_ref()
                                .map_or(0, |e| e.count)) as f64
                    }),
                )]),
            )?)
        };
        // Input events and opening layer cells are bounded, each contributing at most
        // u32::MAX mg. The resulting integer stocks and fluxes fit exactly in f64.
        let tracked_nitrogen_mg = if first.nitrogen.is_some() || second.nitrogen.is_some() {
            let mut n_stocks = Lines::from([
                (
                    "living_plants",
                    line(|s| s.plants.iter().map(|p| p.tracked_mg_n).sum::<u64>() as f64),
                ),
                (
                    "seeds",
                    line(|s| s.nitrogen.as_ref().map_or(0, |n| n.in_seeds_mg_n) as f64),
                ),
                (
                    "surface_mineral",
                    line(|s| s.surface_pools().map(|p| p.mineral_mg_n).sum::<u64>() as f64),
                ),
                (
                    "surface_residue",
                    line(|s| s.surface_pools().map(|p| p.residue_mg_n).sum::<u64>() as f64),
                ),
            ]);
            if has_topsoil {
                n_stocks.insert(
                    "active_topsoil",
                    line(|s| {
                        s.surface_pools()
                            .filter_map(|p| p.active_topsoil.as_ref())
                            .map(|p| p.organic_mg_n)
                            .sum::<u64>() as f64
                    }),
                );
            }
            let mut n_outputs = with_inactive(
                Lines::from([(
                    "exported",
                    line(|s| {
                        (s.nitrogen.as_ref().map_or(0, |n| n.exported_mg_n)
                            - s.seed_budget
                                .to_inactive_land
                                .as_ref()
                                .map_or(0, |e| e.mg_n)) as f64
                    }),
                )]),
                |s| {
                    s.seed_budget
                        .to_inactive_land
                        .as_ref()
                        .map_or(0, |e| e.mg_n) as f64
                },
            );
            if first.nitrogen.as_ref().is_some_and(|n| n.leached_mg_n > 0)
                || second.nitrogen.as_ref().is_some_and(|n| n.leached_mg_n > 0)
            {
                n_outputs.insert(
                    "leached",
                    line(|s| s.nitrogen.as_ref().map_or(0, |n| n.leached_mg_n) as f64),
                );
            }
            Some(MassBalance::new(
                n_stocks,
                Lines::from([
                    (
                        "applied",
                        line(|s| s.nitrogen.as_ref().map_or(0, |n| n.applied_mg_n) as f64),
                    ),
                    (
                        "fixed",
                        line(|s| s.nitrogen.as_ref().map_or(0, |n| n.fixed_mg_n) as f64),
                    ),
                ]),
                n_outputs,
                Lines::from([
                    (
                        "mineralization",
                        line(|s| s.nitrogen.as_ref().map_or(0, |n| n.mineralized_mg_n) as f64),
                    ),
                    (
                        "uptake",
                        line(|s| s.nitrogen.as_ref().map_or(0, |n| n.uptake_mg_n) as f64),
                    ),
                ]),
            )?)
        } else {
            None
        };
        Ok(Self {
            water_m3,
            carbon_mol_c,
            seed_count,
            living_stems,
            tracked_nitrogen_mg,
            recovered_material: (first.recovered_material.is_some()
                || second.recovered_material.is_some())
            .then(|| {
                Lines::from([
                    (
                        "wood_mol_c",
                        line(|s| s.recovered_material.as_ref().map_or(0., |r| r.wood_mol_c)),
                    ),
                    (
                        "leaf_mol_c",
                        line(|s| s.recovered_material.as_ref().map_or(0., |r| r.leaf_mol_c)),
                    ),
                    (
                        "mg_n",
                        line(|s| s.recovered_material.as_ref().map_or(0, |r| r.mg_n) as f64),
                    ),
                ])
            }),
        })
    }
}

impl State {
    fn seeds_in_stock(&self, maternal: bool) -> u64 {
        self.seed_lots
            .values()
            .filter(|lot| {
                (lot.maternal_plant.is_some() || lot.maternal_class.is_some()) == maternal
            })
            .map(|lot| u64::from(lot.count))
            .sum()
    }

    fn surface_pools(&self) -> impl Iterator<Item = &SurfacePools> {
        self.nitrogen.iter().flat_map(|n| n.surface.values())
    }
}

impl Run {
    /// Inspect the published interval (start, end] without moving the active cursor.
    pub fn interval_balance(&self, start: Tick, end: Tick) -> Result<serde_json::Value> {
        self.interval_balance_interruptible(start, end, || false)
    }

    pub fn interval_balance_interruptible(
        &self,
        start: Tick,
        end: Tick,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<serde_json::Value> {
        if start >= end || end > self.state().at {
            return Err(Error::Invalid(
                "balance interval must end by the current cursor and follow its start",
            ));
        }
        let mut run = self.clone();
        run.seek_interruptible(start, &mut cancelled)?;
        let opening = run.snapshot();
        let closing = run.seek_interruptible(end, &mut cancelled)?;
        let balances = PlotBalances::between(&opening, closing)?;
        if cancelled() {
            return Err(Error::Cancelled);
        }
        Ok(serde_json::json!({
            "format":"interval-balance","start_utc_s":start,"end_utc_s":end,
            "scenario_sha256":self.input_hash(),"manifest_sha256":self.manifest_hash()?,
            "opening_state_sha256":opening.hash()?,"closing_state_sha256":closing.hash()?,
            "accounting_code_sha256":PlotBalances::code_hash(),
            "difference_convention":"closing minus opening; boundary events in (start, end]",
            "balances":balances
        }))
    }
}

//! Dynamic soil quality coupling: organic-matter water retention, texture-dependent coarse
//! gravitational drainage, convective nitrate leaching, and mulch-to-humus incorporation
//! (`soil-quality`).
//!
//! Grounded in pedotransfer and solute-transport literature:
//! - Organic matter water-holding capacity: Rawls et al. (2003), Minasny & McBratney (2018)
//! - Texture hydraulic classes & wilting points: Saxton & Rawls (2006)
//! - Convective-dispersive nitrate leaching: Di & Cameron (2002)
use super::*;

pub const SOIL_QUALITY_MODEL: &str = "soil-quality";

/// Literature-grounded organic-matter water-retention slope (Minasny & McBratney 2018:
/// +1.16 vol% AWC per +10 g C kg⁻¹ across 0.30 m topsoil at EcoSim's 0.55 AWC ratio).
fn default_organic_water_m_per_mol_c_m2() -> f64 {
    0.00002
}

/// Upper volumetric cap on organic-matter water-holding bonus (Rawls et al. 2003 sandy topsoil).
fn default_max_organic_water_fraction_of_thickness() -> f64 {
    0.06
}

fn default_organic_retention_half_mol_c_m2() -> f64 {
    80.0
}

fn default_mulch_humification_fraction() -> f64 {
    0.35
}

/// Texture-derived physical defaults for gravitational drainage and nitrate leaching.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureDefaults {
    pub coarse_drainage_per_day: f64,
    pub coarse_retention_floor_fraction: f64,
    pub nitrate_leaching_factor: f64,
}

/// Resolve canonical physical soil defaults from a USDA / site texture label.
pub fn texture_defaults(texture: Option<&str>) -> TextureDefaults {
    let key = texture.unwrap_or("loam").trim().to_ascii_lowercase();
    match key.as_str() {
        "sand" | "desert_sand" | "coarse_sand" => TextureDefaults {
            coarse_drainage_per_day: 0.35,
            coarse_retention_floor_fraction: 0.42,
            nitrate_leaching_factor: 0.85,
        },
        "loamy_sand" | "sandy_loam" => TextureDefaults {
            coarse_drainage_per_day: 0.12,
            coarse_retention_floor_fraction: 0.68,
            nitrate_leaching_factor: 0.55,
        },
        "silt_loam" | "alluvium" | "alluvial" => TextureDefaults {
            coarse_drainage_per_day: 0.0,
            coarse_retention_floor_fraction: 1.0,
            nitrate_leaching_factor: 0.30,
        },
        "clay_loam" => TextureDefaults {
            coarse_drainage_per_day: 0.0,
            coarse_retention_floor_fraction: 1.0,
            nitrate_leaching_factor: 0.20,
        },
        "clay" | "oxisol" => TextureDefaults {
            coarse_drainage_per_day: 0.0,
            coarse_retention_floor_fraction: 1.0,
            nitrate_leaching_factor: 0.15,
        },
        _ => TextureDefaults {
            coarse_drainage_per_day: 0.0,
            coarse_retention_floor_fraction: 1.0,
            nitrate_leaching_factor: 0.35,
        },
    }
}

/// Opt-in scenario configuration coupling organic carbon and soil texture to hydrology and N.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SoilQualityConfig {
    pub model: String,
    pub provenance: String,
    /// Optional texture class override (`sand`, `sandy_loam`, `loam`, `silt_loam`, `clay_loam`,
    /// `clay`). Defaults to `soil_profile.texture` when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    /// Additional surface water-holding depth (m) per `mol C / m²` of active topsoil carbon.
    #[serde(default = "default_organic_water_m_per_mol_c_m2")]
    pub organic_water_m_per_mol_c_m2: f64,
    /// Cap on the organic water-holding bonus as a volumetric fraction of surface layer thickness.
    #[serde(default = "default_max_organic_water_fraction_of_thickness")]
    pub max_organic_water_fraction_of_thickness: f64,
    /// Nitrate leaching mobility per pore volume of percolation (`0..=1`). Defaults by texture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nitrate_leaching_factor: Option<f64>,
    /// Daily gravitational drainage rate for coarse soils (`0..=2 / day`). Defaults by texture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coarse_drainage_per_day: Option<f64>,
    /// Minimum surface capacity fraction retained against coarse drainage at zero organic C.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coarse_retention_floor_fraction: Option<f64>,
    /// Half-saturation active topsoil carbon (`mol C / m²`) for organic retention & CEC buffering.
    #[serde(default = "default_organic_retention_half_mol_c_m2")]
    pub organic_retention_half_mol_c_m2: f64,
    /// Fraction of decaying surface mulch carbon incorporated into `active_topsoil.active_mol_c`
    /// (the remainder is respired as CO₂, preserving exact carbon balance).
    #[serde(default = "default_mulch_humification_fraction")]
    pub mulch_humification_fraction: f64,
}

impl SoilQualityConfig {
    pub fn validate(&self) -> Result<()> {
        if self.model != SOIL_QUALITY_MODEL
            || self.provenance.trim().is_empty()
            || !self.organic_water_m_per_mol_c_m2.is_finite()
            || !(0.0..=0.01).contains(&self.organic_water_m_per_mol_c_m2)
            || !self.max_organic_water_fraction_of_thickness.is_finite()
            || !(0.0..=0.45).contains(&self.max_organic_water_fraction_of_thickness)
            || !positive(self.organic_retention_half_mol_c_m2)
            || !self.mulch_humification_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.mulch_humification_fraction)
            || self
                .nitrate_leaching_factor
                .is_some_and(|v| !v.is_finite() || !(0.0..=1.0).contains(&v))
            || self
                .coarse_drainage_per_day
                .is_some_and(|v| !v.is_finite() || !(0.0..=2.0).contains(&v))
            || self
                .coarse_retention_floor_fraction
                .is_some_and(|v| !v.is_finite() || !(0.1..=1.0).contains(&v))
        {
            return Err(Error::Invalid("invalid soil-quality configuration"));
        }
        Ok(())
    }

    pub fn resolved_texture<'a>(&'a self, profile_texture: Option<&'a str>) -> Option<&'a str> {
        self.texture.as_deref().or(profile_texture)
    }

    pub fn resolved_nitrate_leaching_factor(&self, profile_texture: Option<&str>) -> f64 {
        self.nitrate_leaching_factor.unwrap_or_else(|| {
            texture_defaults(self.resolved_texture(profile_texture)).nitrate_leaching_factor
        })
    }

    pub fn resolved_coarse_drainage_per_day(&self, profile_texture: Option<&str>) -> f64 {
        self.coarse_drainage_per_day.unwrap_or_else(|| {
            texture_defaults(self.resolved_texture(profile_texture)).coarse_drainage_per_day
        })
    }

    pub fn resolved_coarse_retention_floor(&self, profile_texture: Option<&str>) -> f64 {
        self.coarse_retention_floor_fraction.unwrap_or_else(|| {
            texture_defaults(self.resolved_texture(profile_texture)).coarse_retention_floor_fraction
        })
    }
}

/// Surface water-holding capacity (`m³`) for `cell` given its current `active_mol_c` carbon stock.
/// Identical to `w.capacity[cell]` whenever `soil_quality` is disabled.
#[inline]
pub(super) fn effective_surface_capacity_from_active(
    w: &World,
    cell: usize,
    active_mol_c: f64,
) -> f64 {
    let base_cap = w.capacity[cell];
    let Some(cfg) = &w.scenario.soil_quality else {
        return base_cap;
    };
    if cell >= w.cell_count || active_mol_c <= 0.0 || cfg.organic_water_m_per_mol_c_m2 <= 0.0 {
        return base_cap;
    }
    let area = w.area.max(1e-12);
    let active_c_m2 = (active_mol_c / area).max(0.0);
    let thickness_m = w
        .bottoms_m
        .first()
        .copied()
        .unwrap_or_else(|| (base_cap / area / 0.25).max(0.25));
    let max_bonus_m = cfg.max_organic_water_fraction_of_thickness * thickness_m;
    let bonus_m = (active_c_m2 * cfg.organic_water_m_per_mol_c_m2).min(max_bonus_m);
    let max_physical_m3 = (0.85 * thickness_m * area).max(base_cap);
    (base_cap + bonus_m * area).min(max_physical_m3)
}

/// Surface water-holding capacity (`m³`) for `cell` from `state`'s active topsoil pool.
#[inline]
pub(super) fn effective_surface_capacity_m3(w: &World, state: &State, cell: usize) -> f64 {
    if w.scenario.soil_quality.is_none() || cell >= w.cell_count {
        return w.capacity[cell];
    }
    let active_mol_c = state
        .nitrogen
        .as_ref()
        .and_then(|n| n.surface.get(&(cell as u32)))
        .and_then(|p| p.active_topsoil.as_ref())
        .map_or(0.0, |t| t.active_mol_c);
    effective_surface_capacity_from_active(w, cell, active_mol_c)
}

/// Full store capacity vector (`m³`) with surface-layer capacities adjusted for organic matter.
pub(super) fn effective_capacities(w: &World, state: &State) -> Vec<f64> {
    let mut caps = w.capacity.clone();
    if w.scenario.soil_quality.is_some() {
        for (cell, cap) in caps.iter_mut().take(w.cell_count).enumerate() {
            *cap = effective_surface_capacity_m3(w, state, cell);
        }
    }
    caps
}

/// Apply rapid gravitational drainage on coarse-textured soils (e.g. desert sand) when surface
/// moisture exceeds its organic-modulated retention floor. Strictly water-conserving.
pub(super) fn apply_coarse_drainage(
    w: &World,
    state: &mut State,
    step_seconds: i64,
    percolation: &mut [f64],
) {
    let Some(cfg) = &w.scenario.soil_quality else {
        return;
    };
    if w.mesh.is_some() || w.surface.is_some() || step_seconds <= 0 {
        return;
    }
    let k_day = cfg.resolved_coarse_drainage_per_day(w.soil_texture.as_deref());
    if k_day <= 0.0 {
        return;
    }
    let base_floor = cfg.resolved_coarse_retention_floor(w.soil_texture.as_deref());
    let dt_days = step_seconds as f64 / 86_400.0;
    let frac = 1.0 - (-k_day * dt_days).exp();
    let area = w.area.max(1e-12);
    for cell in 0..w.cell_count {
        let active_mol_c = state
            .nitrogen
            .as_ref()
            .and_then(|n| n.surface.get(&(cell as u32)))
            .and_then(|p| p.active_topsoil.as_ref())
            .map_or(0.0, |t| t.active_mol_c);
        let eff_cap = effective_surface_capacity_from_active(w, cell, active_mol_c);
        let active_c_m2 = (active_mol_c / area).max(0.0);
        let organic_boost = active_c_m2 / (active_c_m2 + cfg.organic_retention_half_mol_c_m2);
        let floor_frac = (base_floor + (1.0 - base_floor) * organic_boost).clamp(0.1, 1.0);
        let floor_m3 = eff_cap * floor_frac;
        let excess = (state.soil_m3[cell] - floor_m3).max(0.0);
        if excess <= 1e-15 {
            continue;
        }
        let drained = (excess * frac).min(state.soil_m3[cell]);
        if drained <= 0.0 {
            continue;
        }
        state.soil_m3[cell] -= drained;
        if w.bottoms_m.is_empty() {
            state.budget.drainage_m3 += drained;
        } else {
            w.percolate_below_surface(state, cell, drained);
        }
        if let Some(p) = percolation.get_mut(cell) {
            *p += drained;
        }
    }
}

/// Convective-dispersive nitrate leaching from surface mineral N driven by downward percolation
/// out of layer 0. Strictly nitrogen-conserving (`pool.mineral_mg_n -= leached; n.leached_mg_n += leached`).
pub(super) fn leach_mineral_n(w: &World, state: &mut State, cell: usize, percolation_m3: f64) {
    let Some(cfg) = &w.scenario.soil_quality else {
        return;
    };
    if percolation_m3 <= 1e-15 || w.nitrogen_tiles.is_some() || cell >= w.cell_count {
        return;
    }
    let k_leach = cfg.resolved_nitrate_leaching_factor(w.soil_texture.as_deref());
    if k_leach <= 0.0 {
        return;
    }
    let Some(n) = state.nitrogen.as_mut() else {
        return;
    };
    let Some(pool) = n.surface.get_mut(&(cell as u32)) else {
        return;
    };
    if pool.mineral_mg_n == 0 {
        return;
    }
    let active_mol_c = pool.active_topsoil.as_ref().map_or(0.0, |t| t.active_mol_c);
    let eff_cap = effective_surface_capacity_from_active(w, cell, active_mol_c);
    if eff_cap <= 1e-15 {
        return;
    }
    let active_c_m2 = (active_mol_c / w.area.max(1e-12)).max(0.0);
    let organic_boost = active_c_m2 / (active_c_m2 + cfg.organic_retention_half_mol_c_m2);
    let k_eff = k_leach * (1.0 - 0.35 * organic_boost);
    let pv = (percolation_m3 / eff_cap).max(0.0);
    let frac = (1.0 - (-k_eff * pv).exp()).clamp(0.0, 1.0);
    let leached = ((pool.mineral_mg_n as f64) * frac)
        .floor()
        .min(pool.mineral_mg_n as f64) as u64;
    if leached > 0 {
        pool.mineral_mg_n -= leached;
        n.leached_mg_n += leached;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::living::{Action, Event, NitrogenFlow, Run};

    fn soil_quality_scenario(texture: &str, active_c_m2: f64, rain_m_per_day: f64) -> String {
        let start = 1_704_067_200_i64; // 2024-01-01T00:00:00Z
        let end = start + 10 * 86_400;
        let area = 4.0; // 2 m x 2 m cell
        let surf_cap = if texture == "sand" { 0.030 } else { 0.081 };
        let sub_cap = if texture == "sand" { 0.070 } else { 0.180 };
        let surf_water = surf_cap * 0.90;
        let sub_water = sub_cap * 0.70;
        serde_json::json!({
            "model": "living-garden",
            "step_seconds": 3600,
            "environment": {
                "schema": 1,
                "model": "synthetic-garden-environment",
                "site": { "latitude_deg": -25.0, "longitude_deg": -53.0 },
                "grid": { "columns": 2, "rows": 1, "width_m": 2.0 },
                "capacity_m": [surf_cap, surf_cap],
                "initial_water_m": [surf_water, surf_water],
                "forcing": [{
                    "start": start,
                    "end": end,
                    "direct_normal_ppfd": 700.0,
                    "diffuse_horizontal_ppfd": 140.0,
                    "rain_m": rain_m_per_day * 10.0,
                    "wind_east_m_s": 1.0,
                    "wind_north_m_s": 0.0,
                    "air": { "dry_bulb_k": 298.15, "relative_humidity": 0.55 }
                }]
            },
            "soil_profile": {
                "texture": texture,
                "source": "Synthetic unit test profile",
                "surface_thickness_m": 0.30,
                "lower": [{
                    "thickness_m": 0.70,
                    "capacity_m": [sub_cap, sub_cap],
                    "initial_water_m": [sub_water, sub_water]
                }]
            },
            "topsoil_turnover": {
                "model": "active-topsoil-turnover",
                "provenance": "Unit test active topsoil",
                "surface_depth_m": 0.30,
                "per_day_at_reference": 0.002,
                "reference_temperature_k": 293.15,
                "q10": 2.0,
                "detritus": {
                    "nonwoody_per_day_at_reference": 0.02,
                    "wood_per_day_at_reference": 0.002,
                    "retained_c_fraction": 0.35
                },
                "cells": [
                    { "cell": 0, "active_mol_c": active_c_m2 * area, "organic_mg_n": 1000 },
                    { "cell": 1, "active_mol_c": active_c_m2 * area, "organic_mg_n": 1000 }
                ]
            },
            "soil_quality": {
                "model": "soil-quality",
                "provenance": "Unit test soil quality coupling"
            },
            "clonal_sward": {
                "model": "clonal-sward",
                "provenance": "Unit test mulch humification",
                "initial_mulch_mol_c_m2": [100.0, 0.0]
            },
            "leaf_response": {
                "quantum_yield_mol_co2_per_mol_photons": 0.04,
                "gross_capacity_umol_co2_m2_s": 16.0,
                "curvature": 0.75,
                "dark_respiration_umol_co2_m2_s": 1.0
            },
            "leaf_m2_per_mol_structural_c": 0.5,
            "water_m3_per_mol_gross_c": 0.012,
            "growth_fraction": 0.65,
            "plants": [],
            "events": []
        })
        .to_string()
    }

    #[test]
    fn desert_sand_drains_and_leaches_while_amend_soil_recovers_capacity_and_conserves_mass() {
        let start = 1_704_067_200_i64;
        // Heavy rain (15 mm/day = 75 mm over 5 days) + mineral N fertilizer on barren sand vs
        // compost-amended sand.
        let sand_json = soil_quality_scenario("sand", 2.0, 0.015);
        let mut barren = Run::from_json(sand_json.as_bytes())
            .expect("sand run")
            .with_strict_process_guards(true);
        let mut amended = Run::from_json(sand_json.as_bytes())
            .expect("amended sand run")
            .with_strict_process_guards(true);

        // Fertilize both at hour 1 so mineral N is present during percolation.
        let fert_event = Event {
            at: Tick(start + 3600),
            sequence: 1,
            action: Action::Nitrogen {
                flow: NitrogenFlow::Apply {
                    east_m: 1.0,
                    north_m: 1.0,
                    mg_n: 5000,
                },
            },
        };
        barren.schedule(fert_event.clone()).expect("fert barren");
        amended
            .schedule_many(vec![
                fert_event,
                Event {
                    at: Tick(start + 3600),
                    sequence: 2,
                    action: Action::AmendSoil {
                        cells: vec![0],
                        organic_mol_c_per_m2: 180.0,
                        organic_mg_n_per_m2: 3600,
                    },
                },
            ])
            .expect("fert+amend");

        let end = Tick(start + 5 * 86_400);
        barren.seek(end).expect("barren seek");
        amended.seek(end).expect("amended seek");

        let cap_barren = barren.effective_surface_capacity_m()[0];
        let cap_amended = amended.effective_surface_capacity_m()[0];
        assert!(
            cap_amended > cap_barren + 0.003,
            "compost amendment must raise surface water capacity ({cap_barren:.4} -> {cap_amended:.4})"
        );
        assert!(
            amended.state().soil_m3[0] > barren.state().soil_m3[0],
            "amended sand must hold more surface moisture ({:.4} vs {:.4})",
            amended.state().soil_m3[0],
            barren.state().soil_m3[0]
        );
        let leached_barren = barren.state().nitrogen.as_ref().unwrap().leached_mg_n;
        let leached_amended = amended.state().nitrogen.as_ref().unwrap().leached_mg_n;
        assert!(
            leached_barren > 500,
            "heavy rain through desert sand must leach dissolved nitrate (got {leached_barren})"
        );
        assert!(
            leached_amended < leached_barren,
            "humus amendment must buffer nitrate leaching ({leached_amended} < {leached_barren})"
        );

        // Exact conservation across Water, Carbon, and Nitrogen!
        for run in [&barren, &amended] {
            let st = run.state();
            assert!(st.budget.water_residual_m3.abs() < 1e-9);
            assert!(st.budget.carbon_residual_mol_c.abs() < 1e-9);
            assert_eq!(st.nitrogen.as_ref().unwrap().residual_mg_n(&st.plants), 0);
            let bal = run.interval_balance(Tick(start), end).expect("balance");
            let n_res = bal["balances"]["tracked_nitrogen_mg"]["residual"]
                .as_f64()
                .unwrap();
            let c_res = bal["balances"]["carbon_mol_c"]["residual"]
                .as_f64()
                .unwrap();
            let w_res = bal["balances"]["water_m3"]["residual"].as_f64().unwrap();
            assert!(w_res.abs() < 1e-9, "water balance residual {w_res}");
            assert!(c_res.abs() < 1e-9, "carbon balance residual {c_res}");
            assert!(n_res.abs() < 1e-9, "nitrogen balance residual {n_res}");
        }
    }

    #[test]
    fn mulch_decay_humifies_carbon_into_active_topsoil_with_exact_conservation() {
        let start = 1_704_067_200_i64;
        // Cell 0 starts with 100 mol C/m² mulch, Cell 1 starts with 0 mulch.
        let json = soil_quality_scenario("loam", 10.0, 0.005);
        let mut run = Run::from_json(json.as_bytes())
            .expect("mulch run")
            .with_strict_process_guards(true);
        let end = Tick(start + 8 * 86_400);
        run.seek(end).expect("mulch seek");

        let (c_m2, _) = run.surface_active_topsoil_m2();
        assert!(
            c_m2[0] > c_m2[1] + 0.1,
            "mulched cell must accumulate humus C relative to bare cell ({:.3} vs {:.3})",
            c_m2[0],
            c_m2[1]
        );
        assert!(run.state().budget.carbon_residual_mol_c.abs() < 1e-9);
        assert_eq!(
            run.state()
                .nitrogen
                .as_ref()
                .unwrap()
                .residual_mg_n(&run.state().plants),
            0
        );
    }
}

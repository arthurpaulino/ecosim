//! Can the existing growth and seasonal canopy processes predict the oak LAI contrast?
pub(crate) mod carbon;
use super::*;
use ecosim::living::{AllometricRule, Form, SEASONAL_CANOPY_MODEL, SeasonalCanopyState};

const OPENING: f64 = (2.49 + 2.58) / 2.;
const LEAF_SHARE: f64 = 0.14;
const SHED: f64 = 0.25;
const FLUSH: f64 = 0.4;

fn wetness(available: f64) -> f64 {
    let wilt = WaterEnergyPhysiology::default().wilting_capacity_fraction;
    wilt + (1. - wilt) * available
}

pub(super) fn base(site: &Site, dry: bool) -> Result<Value> {
    let mut s = scenario(site, &forcing_hours(dry)?, OPENING);
    configure(&mut s, true, LOW_G1);
    s["model"] = json!("living-garden");
    s.as_object_mut()
        .unwrap()
        .remove("leaf_m2_per_mol_structural_c");
    let mut allocation = tower_allocation();
    allocation["initial"] = json!({"leaf_fraction":LEAF_SHARE,"root_fraction":LEAF_SHARE*0.8});
    allocation["construction_yield"] = json!(0.75);
    s["organ_allocation"] = allocation;
    let structural = OPENING * CELL_M.powi(2) / LEAF_M2_PER_MOL_C / LEAF_SHARE;
    s["plants"][0]["structural_mol_c"] = json!(structural);
    s["plants"][0]["reserve_mol_c"] = json!(0.125 * structural);
    // Start above the shedding threshold, then let 2003 weather establish the stocks.
    for path in ["/environment", "/soil_profile/lower/0"] {
        let layer = s.pointer_mut(path).ok_or("missing soil layer")?;
        layer["initial_water_m"][0] =
            json!(layer["capacity_m"][0].as_f64().ok_or("soil capacity")? * wetness(0.5));
    }
    Ok(s)
}

// Limousin et al. (2009), p. 2166. Litter dry mass is 11% below living
// leaf mass. Assume half of living dry mass is carbon. Keep absolute
// opening wood, roots, reserve and the fine-root target fixed.
pub(super) const OAK_AREA: f64 = 12.0 / (0.5 * 212.8 / 0.89);

pub(super) fn carbon_cost(s: &mut Value, area: f64, maintenance: bool) {
    let old_leaf = OPENING * CELL_M.powi(2) / LEAF_M2_PER_MOL_C;
    let roots = old_leaf * 0.8;
    let wood = old_leaf / LEAF_SHARE - old_leaf - roots;
    let leaf = OPENING * CELL_M.powi(2) / area;
    let structural = leaf + roots + wood;
    let organ = &mut s["organ_allocation"];
    organ["leaf_m2_per_mol_leaf_c"] = json!(area);
    organ["wood_maintenance_per_day"] = json!(if maintenance { 0.00035 } else { 0. });
    organ["root_maintenance_per_day"] = json!(if maintenance { 0.002 } else { 0. });
    if area == LEAF_M2_PER_MOL_C {
        organ["initial"] = json!({"leaf_fraction":LEAF_SHARE,"root_fraction":LEAF_SHARE*0.8});
        s["plants"][0]["structural_mol_c"] =
            json!(OPENING * CELL_M.powi(2) / LEAF_M2_PER_MOL_C / LEAF_SHARE);
    } else {
        organ["initial"] =
            json!({"leaf_fraction":leaf/structural,"root_fraction":roots/structural});
        s["plants"][0]["structural_mol_c"] = json!(structural);
        s["allometric_growth"]["forms"]["tree"]["root_to_leaf_ratio"] = json!(roots / leaf);
    }
}

pub(super) fn treatment(s: &mut Value, site: &Site, turnover: bool, recovery: Option<f64>) {
    let mut rule = AllometricRule::default_for_form(Form::Tree);
    rule.max_height_m = site.canopy_height_m;
    rule.max_leaf_area_m2 = OPENING * CELL_M.powi(2);
    if !turnover {
        rule.leaf_turnover_per_day = 0.;
    }
    s["allometric_growth"] =
        json!({"model": ecosim::living::BIOMECHANICAL_GROWTH_MODEL, "forms": {"tree": rule}});
    s.as_object_mut().unwrap().remove("seasonal_canopy");
    if let Some(recover) = recovery {
        s["seasonal_canopy"] = json!({"model":SEASONAL_CANOPY_MODEL,
            "provenance":"Partial shedding sensitivity. Thresholds expressed relative to wilting and field capacity.",
            "rules":[{"plant_id":1,"trigger":{"kind":"drought_deciduous","shed_below_wetness":wetness(0.1),
                "flush_above_wetness":wetness(recover)},"shed_leaf_fraction":SHED,"flush_reserve_fraction":FLUSH}]});
    }
}

#[derive(Serialize)]
pub(super) struct CanopyYear {
    #[serde(skip)]
    pub(super) carbon: carbon::Ledger,
    pub(super) year: i32,
    pub(super) days: usize,
    pub(super) mean_lai: f64,
    min_lai: f64,
    end_lai: f64,
    dormant_days: usize,
    sheds: u64,
    flushes: u64,
    shed_mol_c: f64,
    flush_spend_mol_c: f64,
    end_reserve_mol_c: f64,
    end_leaf_mol_c: f64,
    end_root_mol_c: f64,
    end_wood_mol_c: f64,
}

pub(super) fn replay(
    s: &Value,
    offset: i64,
    dry: bool,
) -> Result<(Vec<Annual>, Vec<CanopyYear>, f64)> {
    let mut canopy = vec![];
    let mut sum = 0.;
    let mut count = 0;
    let mut previous = SeasonalCanopyState::default();
    let mut shed = 0.;
    let mut spent = 0.;
    let annual = observe_years(s, offset, dry, true, |run, year| {
        let mut total = 0.;
        let mut ledger = carbon::Ledger::open(run);
        let mut min = OPENING;
        let mut dormant = 0;
        let days = ((year_start(year + 1) - year_start(year)) / 86400) as usize;
        for day in 1..=days {
            let wilt = WaterEnergyPhysiology::default().wilting_capacity_fraction;
            let water_mm = run.state().total_soil_water_m3() * 1000. / CELL_M.powi(2);
            ledger
                .opening_available
                .push((water_mm / SITE_AVAILABLE_MM - wilt / (1. - wilt)).clamp(0., 1.));
            let state = run.seek(Tick(year_start(year) - offset + day as i64 * 86400))?;
            let p = &state.plants[0];
            ledger.sample(
                p.reserve_mol_c,
                state.budget.assimilation_mol_c,
                state.budget.respiration_mol_c,
            );
            let lai = p.leaf_area_m2 / CELL_M.powi(2);
            if !(0. ..=OPENING + 1e-8).contains(&lai)
                || state.budget.carbon_residual_mol_c.abs() > 1e-6
                || state.budget.water_residual_m3.abs() > 1e-6
            {
                return Err("canopy limit or budget failure".into());
            }
            min = min.min(lai);
            total += lai;
            dormant += usize::from(run.is_plant_canopy_dormant(run.state().plants[0].id));
        }
        if year >= 2004 {
            sum += total;
            count += days;
        }
        let state = run.state();
        let tracker: SeasonalCanopyState = state
            .process_states
            .get(SEASONAL_CANOPY_MODEL)
            .cloned()
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default();
        let p = &state.plants[0];
        let o = p.organs.as_ref().ok_or("missing tree organs")?;
        canopy.push(CanopyYear {
            carbon: ledger.close(run),
            year,
            days,
            mean_lai: total / days as f64,
            min_lai: min,
            end_lai: p.leaf_area_m2 / CELL_M.powi(2),
            dormant_days: dormant,
            sheds: tracker.cumulative_sheds - previous.cumulative_sheds,
            flushes: tracker.cumulative_flushes - previous.cumulative_flushes,
            shed_mol_c: o.shed_to_litter_mol_c - shed,
            flush_spend_mol_c: o.reserve_spent_on_flush_mol_c - spent,
            end_reserve_mol_c: p.reserve_mol_c,
            end_leaf_mol_c: o.leaf_mol_c,
            end_root_mol_c: o.root_mol_c,
            end_wood_mol_c: o.wood_mol_c,
        });
        previous = tracker;
        shed = o.shed_to_litter_mol_c;
        spent = o.reserve_spent_on_flush_mol_c;
        Ok(())
    })?;
    Ok((annual, canopy, sum / count as f64))
}

pub(crate) fn report() -> Result<Value> {
    let site = sites()?
        .into_iter()
        .find(|s| s.code == "FR-Pue")
        .ok_or("missing site")?;
    let mut c = base(&site, false)?;
    let mut d = base(&site, true)?;
    let mut arms = json!({});
    for (name, turnover, threshold, area, maintenance) in [
        ("fixed", false, None, LEAF_M2_PER_MOL_C, false),
        ("turnover", true, None, LEAF_M2_PER_MOL_C, false),
        ("shed", false, Some(0.5), LEAF_M2_PER_MOL_C, false),
        ("both", true, Some(0.5), LEAF_M2_PER_MOL_C, false),
        ("later", true, Some(0.8), LEAF_M2_PER_MOL_C, false),
        ("oak_cost", true, Some(0.5), OAK_AREA, false),
        ("oak_maintenance", true, Some(0.5), OAK_AREA, true),
    ] {
        for s in [&mut c, &mut d] {
            treatment(s, &site, turnover, threshold);
            carbon_cost(s, area, maintenance);
        }
        let (control, cc, cl) = replay(&c, site.utc_offset_s, false)?;
        let (dry, dc, dl) = replay(&d, site.utc_offset_s, true)?;
        let (reduction, scores) = paired_scores(&control, &dry)?;
        arms[name] = json!({"stated":{"leaf_area_per_mol_c":area,"maintenance":maintenance,"recovery_available":threshold,"leaf_turnover_per_day":c["allometric_growth"]["forms"]["tree"]["leaf_turnover_per_day"]},
            "control":control,"dry":dry,"control_canopy":cc,"dry_canopy":dc,
            "mean_lai":{"control":cl,"dry":dl,"reduction":cl-dl},"reduction_mm":reduction,"scores":scores});
    }
    Ok(
        json!({"protocol":"pue-recovery","source":"PLUMBER2 v1.0 CC BY 4.0, Limousin et al. 2009 Table 1 and pp. 2170–2171",
        "weather_sha256":ecosim::checksum(WEATHER.as_bytes()),"observations":{"control_lai":1.89,"dry_lai":1.55},
        "stated":{"opening_lai":OPENING,"available_mm":SITE_AVAILABLE_MM,"g1":LOW_G1,
        "shed_available":0.1,"shed_fraction":SHED,"flush_reserve_fraction":FLUSH},"arms":arms}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn treatment_changes_rain_only_and_prescribes_no_leaf_events() -> Result<()> {
        let site = sites()?.into_iter().find(|s| s.code == "FR-Pue").unwrap();
        let mut control = base(&site, false)?;
        let mut dry = base(&site, true)?;
        for s in [&mut control, &mut dry] {
            treatment(s, &site, true, Some(0.5));
            assert_eq!(s["events"], json!([]));
            for hour in s["environment"]["forcing"].as_array_mut().unwrap() {
                hour.as_object_mut().unwrap().remove("rain_m").unwrap();
            }
        }
        assert_eq!(control, dry);
        treatment(&mut control, &site, false, None);
        assert!(control.get("seasonal_canopy").is_none());
        assert_eq!(
            control["allometric_growth"]["forms"]["tree"]["leaf_turnover_per_day"],
            0.
        );
        Ok(())
    }

    #[test]
    fn changing_leaf_mass_preserves_other_opening_stocks() -> Result<()> {
        let site = sites()?.into_iter().find(|s| s.code == "FR-Pue").unwrap();
        let mut s = base(&site, false)?;
        let mut stocks = vec![];
        for area in [LEAF_M2_PER_MOL_C, OAK_AREA] {
            treatment(&mut s, &site, true, Some(0.5));
            carbon_cost(&mut s, area, false);
            let p = &s["plants"][0];
            let a = &s["organ_allocation"]["initial"];
            let mass = p["structural_mol_c"].as_f64().unwrap();
            let leaf = mass * a["leaf_fraction"].as_f64().unwrap();
            let root = mass * a["root_fraction"].as_f64().unwrap();
            assert!((leaf * area / CELL_M.powi(2) - OPENING).abs() < 1e-9);
            assert!(
                (leaf
                    * s["allometric_growth"]["forms"]["tree"]["root_to_leaf_ratio"]
                        .as_f64()
                        .unwrap()
                    - root)
                    .abs()
                    < 1e-9
            );
            stocks.push([
                mass - leaf - root,
                root,
                p["reserve_mol_c"].as_f64().unwrap(),
            ]);
        }
        for (a, b) in stocks[0].iter().zip(stocks[1]) {
            assert!((a - b).abs() < 1e-9);
        }
        Ok(())
    }

    #[test]
    fn thresholds_are_fractions_above_wilting() {
        for (available, expected) in [(0.1, 0.505), (0.5, 0.725), (0.8, 0.89)] {
            assert!((wetness(available) - expected).abs() < 1e-9);
        }
    }
}

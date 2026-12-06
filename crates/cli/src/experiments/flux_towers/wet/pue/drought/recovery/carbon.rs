//! Carbon-stock sensitivity at Puéchabon. All carbon depths in g C per m² ground.
use super::*;
pub(crate) mod season;

const UNIT: f64 = 12. / (CELL_M * CELL_M);
const LIFE_DAYS: f64 = (683. + 690.) / 2.;
const EFFLUX: f64 = 0.36;

// Gavinet et al. (2019), Table 1. Stand approximation at quadratic mean DBH.
pub(in super::super) fn wood_g_m2(stems_ha: f64, basal_m2_ha: f64) -> f64 {
    let dbh_cm = 100. * (4. * basal_m2_ha / (std::f64::consts::PI * stems_ha)).sqrt();
    92. * dbh_cm.powf(2.171) * stems_ha / 10000.
}

#[derive(Serialize)]
pub(in super::super) struct Ledger {
    #[serde(skip)]
    pub(super) opening_available: Vec<f64>,
    #[serde(skip)]
    pub(in super::super) daily: Vec<[f64; 2]>,
    #[serde(skip)]
    previous: [f64; 2],
    opening_wood: f64,
    wood_increment: f64,
    opening_reserve: f64,
    min_reserve: f64,
    closing_reserve: f64,
    opening_leaf: f64,
    closing_leaf: f64,
    respiration: f64,
    unpaid_respiration: f64,
}
impl Ledger {
    pub(super) fn open(run: &Run) -> Self {
        let p = &run.state().plants[0];
        let o = p.organs.as_ref().expect("organ model");
        Self {
            opening_available: vec![],
            daily: vec![],
            previous: [
                run.state().budget.assimilation_mol_c,
                run.state().budget.respiration_mol_c,
            ],
            opening_wood: o.wood_mol_c * UNIT,
            wood_increment: 0.,
            opening_reserve: p.reserve_mol_c * UNIT,
            min_reserve: f64::INFINITY,
            closing_reserve: 0.,
            opening_leaf: o.leaf_mol_c * UNIT,
            closing_leaf: 0.,
            respiration: run.state().budget.respiration_mol_c * UNIT,
            unpaid_respiration: p.unmet_respiration_mol_c * UNIT,
        }
    }
    pub(super) fn sample(&mut self, reserve: f64, gross: f64, respiration: f64) {
        self.daily.push([
            (gross - self.previous[0]) * UNIT,
            (respiration - self.previous[1]) * UNIT,
        ]);
        self.previous = [gross, respiration];
        self.min_reserve = self.min_reserve.min(reserve * UNIT);
    }
    pub(super) fn close(mut self, run: &Run) -> Self {
        let p = &run.state().plants[0];
        let o = p.organs.as_ref().expect("organ model");
        self.wood_increment = o.wood_mol_c * UNIT - self.opening_wood;
        self.closing_leaf = o.leaf_mol_c * UNIT;
        self.closing_reserve = p.reserve_mol_c * UNIT;
        self.respiration = run.state().budget.respiration_mol_c * UNIT - self.respiration;
        self.unpaid_respiration = p.unmet_respiration_mol_c * UNIT - self.unpaid_respiration;
        self
    }
}

pub(in super::super) fn set_stock(s: &mut Value, wood: f64, fill: bool) {
    let leaf = OPENING * CELL_M.powi(2) / OAK_AREA;
    let root = OPENING * CELL_M.powi(2) * 0.8 / LEAF_M2_PER_MOL_C;
    let mass = wood / UNIT + leaf + root;
    s["organ_allocation"]["initial"] = json!({"leaf_fraction":leaf/mass,"root_fraction":root/mass});
    s["plants"][0]["structural_mol_c"] = json!(mass);
    if fill {
        s["plants"][0]["reserve_mol_c"] = json!(0.125 * mass);
    }
}

pub(in super::super) fn summary(history: &[CanopyYear]) -> Value {
    let mut leaf_days = 0.;
    let mut litter = 0.;
    let mut wood = 0.;
    let mut rows = vec![];
    for y in history {
        let shed = y.shed_mol_c * UNIT;
        if y.year >= 2004 {
            leaf_days += y.mean_lai * 12. / OAK_AREA * y.days as f64;
            litter += shed;
            wood += y.carbon.wood_increment;
        }
        rows.push(json!({"year":y.year,"ledger":y.carbon,"mean_lai":y.mean_lai,"days":y.days,
            "shed_leaf":shed,"flush_spend":y.flush_spend_mol_c*UNIT,"sheds":y.sheds,"flushes":y.flushes}));
    }
    json!({"years":rows,"mean_wood_increment":wood/4.,"mean_shed_leaf":litter/4.,"leaf_residence_days":leaf_days/litter})
}

pub(crate) fn report(daily_control: bool) -> Result<Value> {
    let site = sites()?
        .into_iter()
        .find(|s| s.code == "FR-Pue")
        .ok_or("missing site")?;
    let mut c = base(&site, false)?;
    let mut d = if daily_control {
        None
    } else {
        Some(base(&site, true)?)
    };
    let original_reserve = c["plants"][0]["reserve_mol_c"].clone();
    let control = wood_g_m2(5933., 24.9);
    let dry = wood_g_m2(6433., 29.8);
    let wood = (control + dry) / 2.;
    let standard = AllometricRule::default_for_form(Form::Tree).leaf_turnover_per_day;
    // Annual survival with one shedding pulse is (1-SHED)*exp(-365.25*k).
    let adjusted = 1. / LIFE_DAYS + (1. - SHED).ln() / 365.25;
    let mut arms = json!({});
    for (name, inventory, fill, rate, turnover) in [
        ("reference", false, false, 0.00035, standard),
        ("wood", true, false, 0.00035, standard),
        ("buffer", true, true, 0.00035, standard),
        ("efflux", true, true, EFFLUX / wood, standard),
        ("longevity", true, true, EFFLUX / wood, 1. / LIFE_DAYS),
        ("pulse", true, true, EFFLUX / wood, adjusted),
        ("buffer_pulse", true, true, 0.00035, adjusted),
    ] {
        for s in std::iter::once(&mut c).chain(d.iter_mut()) {
            treatment(s, &site, true, Some(0.5));
            carbon_cost(s, OAK_AREA, true);
            s["plants"][0]["reserve_mol_c"] = original_reserve.clone();
            if inventory {
                set_stock(s, wood, fill);
            }
            s["organ_allocation"]["wood_maintenance_per_day"] = json!(rate);
            s["allometric_growth"]["forms"]["tree"]["leaf_turnover_per_day"] = json!(turnover);
        }
        let (ca, cc, cl) = replay(&c, site.utc_offset_s, false)?;
        let Some(dry_scene) = d.as_ref() else {
            let days: Vec<_> = cc
                .iter()
                .filter(|y| y.year >= 2004)
                .flat_map(|y| &y.carbon.daily)
                .collect();
            arms[name] = json!(days);
            continue;
        };
        let (da, dc, dl) = replay(dry_scene, site.utc_offset_s, true)?;
        let (reductions, scores) = paired_scores(&ca, &da)?;
        arms[name] = json!({"stated":{"inventory":inventory,"fill_buffer":fill,"wood_rate":rate,"leaf_rate":turnover},
            "control":ca,"dry":da,"control_carbon":summary(&cc),"dry_carbon":summary(&dc),
            "mean_lai":{"control":cl,"dry":dl,"reduction":cl-dl},"reduction_mm":reductions,"scores":scores});
    }
    if daily_control {
        return Ok(
            json!({"protocol":"pue-carbon-daily","weather_sha256":ecosim::checksum(WEATHER.as_bytes()),
          "start":"2004-01-01","units":"g C/m²/day","columns":["gross","plant_respiration"],"arms":arms}),
        );
    }
    Ok(
        json!({"protocol":"pue-carbon","source":"PLUMBER2 v1.0 CC BY 4.0, Gavinet et al. 2019, Limousin et al. 2009, Rodríguez-Calcerrada et al. 2014",
        "weather_sha256":ecosim::checksum(WEATHER.as_bytes()),"carbon_units":"g C/m²",
        "stated":{"control_stems_ha":5933,"control_basal_m2_ha":24.9,"dry_stems_ha":6433,"dry_basal_m2_ha":29.8,
        "control_life_days":683,"dry_life_days":690,"stem_efflux_g_c_m2_day":EFFLUX,"wood_range":[14,170],"litter_range":[52,180]},
        "opening_wood_estimates":{"control":control,"dry":dry,"shared":wood},"arms":arms}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacing_wood_preserves_foliage_and_roots() -> Result<()> {
        let site = sites()?.into_iter().find(|s| s.code == "FR-Pue").unwrap();
        let mut s = base(&site, false)?;
        let initial = s["plants"][0]["reserve_mol_c"].as_f64().unwrap();
        treatment(&mut s, &site, true, Some(0.5));
        carbon_cost(&mut s, OAK_AREA, true);
        let wood = wood_g_m2(5933., 24.9);
        assert!((wood - 4098.52).abs() < 0.01);
        for fill in [false, true] {
            set_stock(&mut s, wood, fill);
            let mass = s["plants"][0]["structural_mol_c"].as_f64().unwrap();
            let f = &s["organ_allocation"]["initial"];
            let leaf = mass * f["leaf_fraction"].as_f64().unwrap();
            let root = mass * f["root_fraction"].as_f64().unwrap();
            assert!((leaf * OAK_AREA / CELL_M.powi(2) - OPENING).abs() < 1e-9);
            assert!((root - 338.).abs() < 1e-9);
            assert!(((mass - leaf - root) * UNIT - wood).abs() < 1e-9);
            let reserve = s["plants"][0]["reserve_mol_c"].as_f64().unwrap();
            assert_eq!(reserve, if fill { mass * 0.125 } else { initial });
        }
        Ok(())
    }
}

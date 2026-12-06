//! Restoration-plan juvenile growth diagnostic.
pub(crate) mod water;
use super::*;
use crate::leaf_evaluation::Errors;
use ecosim::checksum;
use serde::Serialize;

const PLAN: &[u8] = include_bytes!("../../../../data/restoration-planting/plan.json");
const WEATHER: &[u8] = include_bytes!("../../../../data/restoration-planting/weather.json");
const HEIGHT: &[u8] = include_bytes!("../../../../data/sites/dois-vizinhos/height.csv");
const CROWN: &[u8] = include_bytes!("../../../../data/sites/dois-vizinhos/structure.csv");
const TRANSFER: &[u8] = include_bytes!("../../../../data/sites/carrancas/trema.csv");

#[derive(Deserialize, Serialize)]
struct Observation {
    site: u32,
    month: u32,
    height_m: Option<f64>,
    crown_m2: Option<f64>,
}

#[derive(Serialize)]
struct Census {
    month: u32,
    height_m: f64,
    crown_m2: f64,
    leaf_m2: f64,
    wood_mol_c: f64,
    leaf_mol_c: f64,
    root_mol_c: f64,
    reserve_mol_c: f64,
    litter_mol_c: f64,
    assimilation_mol_c: f64,
    respiration_mol_c: f64,
    construction_respiration_mol_c: f64,
    unmet_respiration_mol_c: f64,
    transpiration_m3: f64,
    water_residual_m3: f64,
    carbon_residual_mol_c: f64,
    all_carbon_to_wood_height_m: f64,
}

#[derive(Serialize)]
struct Trial {
    name: &'static str,
    height_exponent: f64,
    saturation_se_offset: i32,
    root_multiplier: f64,
    censuses: Vec<Census>,
    closing_state_sha256: String,
}

fn planting(block: usize) -> Result<Planting> {
    let mut plan: Value = serde_json::from_slice(PLAN)?;
    plan["years"] = json!(4);
    plan["references"] = json!([]);
    plan["blocks"] = json!([plan["blocks"][block]]);
    plan["designs"] = json!({"mixed":{"species":["trema-micranthum"],"note":"Single representative at 3 by 2 m spacing","spacing_m":[18,18]}});
    plan["stated"]["survival"][0]["probability"] = json!(1.);
    plan["stated"]["survival"][0]["source"] = json!("Conditional on survival");
    let mut p = Planting::load(&serde_json::to_vec(&plan)?, WEATHER)?;
    // A single periodic stand column, not a planting plan with edge rows.
    let width = 6_f64.sqrt();
    p.scenario["environment"]["grid"]["width_m"] = json!(width);
    for axis in ["east_m", "north_m"] {
        p.scenario["plants"][0][axis] = json!(width / 2.);
    }
    if p.trees.len() != 1 || p.leaf_profiles != [1] {
        return invalid("expected one Trema");
    }
    Ok(p)
}

fn simulate(
    p: &Planting,
    name: &'static str,
    exponent: f64,
    offset: i32,
    roots: f64,
) -> Result<Trial> {
    let mut scene = p.scenario.clone();
    let mut rule = p.rules[0];
    rule.height_exponent = exponent;
    let entry = &mut scene["allometric_growth"]["species"][0];
    entry["height_exponent"] = json!(exponent);
    entry["root_to_leaf_ratio"] = json!(rule.root_to_leaf_ratio * roots);
    let curve = scene["leaf_profiles"]
        .as_array_mut()
        .ok_or("profiles")?
        .iter_mut()
        .find(|x| x["id"] == 1)
        .ok_or("Trema profile")?;
    let net = &mut curve["net_at_saturation_umol_m2_s"];
    net["mean"] = json!(
        net["mean"].as_f64().ok_or("missing leaf mean")?
            + f64::from(offset) * net["se"].as_f64().ok_or("missing leaf SE")?
    );
    let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
    let stock = &run.state().plants[0];
    let initial = stock.structural_mol_c + stock.reserve_mol_c;
    let mut censuses = vec![];
    for month in (6..=42).step_by(6) {
        let s = run.seek(Tick(boundary(p.first_day, p.utc_offset_h, month)?))?;
        let tree = &s.plants[0];
        let o = tree.organs.as_ref().ok_or("missing organs")?;
        let b = &s.budget;
        let mut basis = tree.height_basis();
        if basis.pool != "wood"
            || b.water_residual_m3.abs() > 1e-6
            || b.carbon_residual_mol_c.abs() > 1e-6
            || tree.height_m > rule.max_height_m
            || tree.leaf_area_m2 > rule.max_leaf_area_m2
        {
            return invalid("juvenile balance, size or organ basis violation");
        }
        basis.current_mol_c = initial + b.assimilation_mol_c;
        censuses.push(Census {
            month,
            height_m: tree.height_m,
            crown_m2: o.foliated_crown_projection_m2,
            leaf_m2: tree.leaf_area_m2,
            wood_mol_c: o.wood_mol_c,
            leaf_mol_c: o.leaf_mol_c,
            root_mol_c: o.root_mol_c,
            reserve_mol_c: tree.reserve_mol_c,
            litter_mol_c: o.shed_to_litter_mol_c,
            assimilation_mol_c: b.assimilation_mol_c,
            respiration_mol_c: b.respiration_mol_c,
            construction_respiration_mol_c: o.construction_respiration_mol_c,
            unmet_respiration_mol_c: tree.unmet_respiration_mol_c,
            transpiration_m3: b.transpiration_m3,
            water_residual_m3: b.water_residual_m3,
            carbon_residual_mol_c: b.carbon_residual_mol_c,
            all_carbon_to_wood_height_m: rule.scaled_height(&basis),
        });
    }
    Ok(Trial {
        name,
        height_exponent: exponent,
        saturation_se_offset: offset,
        root_multiplier: roots,
        censuses,
        closing_state_sha256: run.state().hash()?,
    })
}

fn interpolate(month: u32, f: impl Fn(usize) -> f64) -> f64 {
    let index = (month / 6 - 1) as usize;
    if month.is_multiple_of(6) {
        return f(index);
    }
    f(index) + (f(index + 1) - f(index)) * f64::from(month % 6) / 6.
}

fn select(trials: &[Trial], height24: f64) -> Result<usize> {
    trials
        .iter()
        .enumerate()
        .filter(|(_, t)| t.name == "exponent")
        .min_by(|(_, a), (_, b)| {
            let loss = |t: &Trial| (t.censuses[3].height_m - height24).abs();
            loss(a)
                .total_cmp(&loss(b))
                .then(a.height_exponent.total_cmp(&b.height_exponent))
        })
        .map(|x| x.0)
        .ok_or("no exponent trial".into())
}

fn compare(
    rows: &[Observation],
    reference: &Trial,
    chosen: &Trial,
    heights: &[f64],
    crowns: &[f64],
    rule: &AllometricRule,
) -> Result<Value> {
    let mut scores = BTreeMap::<&str, Errors>::new();
    let ratio = crowns[0] / heights[3].powi(2);
    let mut add = |key, y, x| scores.entry(key).or_default().add(x, y);
    for row in rows {
        let m = row.month;
        if !(6..=42).contains(&m) {
            return invalid("age outside protocol");
        }
        let interp = |t: &Trial, read: fn(&Census) -> f64| interpolate(m, |i| read(&t.censuses[i]));
        if let Some(y) = row.height_m {
            add("reference_height", y, interp(reference, |c| c.height_m));
            add("candidate_height", y, interp(chosen, |c| c.height_m));
            if row.site == 0 {
                add("persistent_height", y, heights[3]);
                add(
                    "trend_height",
                    y,
                    heights[3] + (heights[3] - heights[2]) * f64::from(m - 24) / 6.,
                );
            } else {
                add("source_height", y, interpolate(m, |i| heights[i]));
            }
        }
        if let Some(y) = row.crown_m2 {
            add("reference_crown", y, interp(reference, |c| c.crown_m2));
            add("candidate_crown", y, interp(chosen, |c| c.crown_m2));
            add("persistent_crown", y, crowns[0]);
            if let Some(h) = row.height_m {
                add("known_height_crown", y, rule.target_leaf_area_m2(h) / 3.);
                add("scaled_height_crown", y, ratio * h * h);
            }
        }
    }
    let mut report = json!({});
    for (key, e) in scores {
        report[key] = e.metrics()?;
    }
    Ok(report)
}

pub(crate) fn report() -> Result<Value> {
    let p = planting(0)?;
    let mut trials = Vec::new();
    for i in 6..=14 {
        trials.push(simulate(&p, "exponent", f64::from(i) / 20., 0, 1.)?);
    }
    for se in [-1, 1] {
        trials.push(simulate(&p, "leaf", 0.3, se, 1.)?);
    }
    for roots in [0.5, 2.] {
        trials.push(simulate(&p, "roots", 0.3, 0, roots)?);
    }
    let heights = csv::Reader::from_reader(HEIGHT)
        .deserialize::<(u32, f64)>()
        .enumerate()
        .map(|(i, row)| {
            let (m, h) = row?;
            if m as usize != (i + 1) * 6 {
                return invalid("unexpected height month");
            }
            Ok(h)
        })
        .collect::<Result<Vec<_>>>()?;
    let crowns = csv::Reader::from_reader(CROWN)
        .deserialize::<(u32, u32, f64, f64)>()
        .enumerate()
        .map(|(i, row)| {
            let (m, _, _, c) = row?;
            if m as usize != 24 + i * 6 {
                return invalid("unexpected crown month");
            }
            Ok(c)
        })
        .collect::<Result<Vec<_>>>()?;
    if heights.len() != 7 || crowns.len() != 4 {
        return invalid("missing development census");
    }
    let selected = select(&trials, heights[3])?;
    let later: Vec<_> = (4..7)
        .map(|i| Observation {
            site: 0,
            month: (i as u32 + 1) * 6,
            height_m: Some(heights[i]),
            crown_m2: Some(crowns[i - 3]),
        })
        .collect();
    let transfer = csv::Reader::from_reader(TRANSFER)
        .deserialize::<Observation>()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let score = |rows: &[Observation]| {
        compare(
            rows,
            &trials[0],
            &trials[selected],
            &heights,
            &crowns,
            &p.rules[0],
        )
    };
    Ok(
        json!({"protocol":"juvenile-check","status":"Month 24 height fit only. Later source observations already seen. Carrancas is age-only transfer.",
        "source":"Stolarski et al. (2018), DOI 10.5902/1980509833351. Pereira et al. (1999), CERNE 5(1), pp. 48–49.",
        "input_hashes":{"height":checksum(HEIGHT),"crown":checksum(CROWN),"transfer":checksum(TRANSFER),"weather":checksum(WEATHER),"plan":checksum(PLAN)},
        "stated":{"area_m2":6,"fit_month":24,"leaf_m2_per_crown_m2":3,"stock":p.scenario["plants"][0]},
        "observations":{"height_m":heights,"crown_m2":crowns,"transfer":transfer},
        "selected_exponent":trials[selected].height_exponent,"later":score(&later)?,"transfer":score(&transfer)?,"trials":trials}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_interpolates_between_censuses_including_final_interval() {
        let values = [0., 0., 0., 1., 4., 7., 9.];
        for (month, expected) in [(24, 1.), (28, 3.), (34, 6.), (39, 8.), (42, 9.)] {
            assert_eq!(interpolate(month, |i| values[i]), expected);
        }
    }

    #[test]
    fn representative_tree_has_the_intended_ground_area() -> Result<()> {
        let p = planting(0)?;
        let grid = &p.scenario["environment"]["grid"];
        let width = grid["width_m"].as_f64().unwrap();
        assert!((width * width - 6.).abs() < 1e-12);
        assert_eq!(p.scenario["plants"].as_array().unwrap().len(), 1);
        Ok(())
    }
}

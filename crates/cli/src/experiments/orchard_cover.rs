//! Fixed-leaf-area orchard cover test.
use super::{Errors, Result, Value, crown::optical_column, json};
use ecosim::{
    Tick, checksum,
    living::{LAYERED_EXTINCTION, Run},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(super) const DATA: &[u8] =
    include_bytes!("../../../../data/observations/maule-orchard-cover.csv");

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Group {
    pub(super) site: String,
    pub(super) group: String,
    pub(super) lai: f64,
    pub(super) cover: f64,
    pub(super) interception: f64,
}

// The site is one square metre. Changing the footprint redistributes the same leaves.
fn grid(lai: f64, cover: f64, k: f64, divisions: u32) -> Result<f64> {
    let mut scene = optical_column(lai, k, "Normalized Maule orchard crown cover test", 1.)?;
    scene["organ_allocation"]["one_sided_leaf_m2_per_crown_m2"] = json!(lai / cover);
    if divisions > 1 {
        scene["crown_light"]["refinements"] = json!([{"cell":0,"divisions":divisions}]);
    }
    let forcing = &mut scene["environment"]["forcing"][0];
    forcing["direct_normal_ppfd"] = json!(0.);
    forcing["diffuse_horizontal_ppfd"] = json!(1.);
    let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
    let tree = &run.state().plants[0];
    let organs = tree.organs.as_ref().ok_or("missing organs")?;
    if (tree.leaf_area_m2 - lai).abs() > 1e-10
        || (organs.foliated_crown_projection_m2 - cover).abs() > 1e-10
    {
        return Err("incorrect opening orchard geometry".into());
    }
    let end = Tick(run.state().at.0 + run.step_seconds());
    let ground = run
        .seek(end)?
        .crown_light
        .as_ref()
        .ok_or("missing crown light")?;
    let [transmitted] = ground.ground_ppfd.as_slice() else {
        return Err("expected one orchard cell".into());
    };
    Ok(100. * (1. - transmitted))
}

fn exact(lai: f64, cover: f64, k: f64) -> f64 {
    -100. * cover * (-k * lai / cover).exp_m1()
}

pub(crate) fn report() -> Result<Value> {
    let mut rows = Vec::new();
    let mut scores = BTreeMap::<String, Errors>::new();
    for record in csv::Reader::from_reader(DATA).deserialize::<Group>() {
        let row = record?;
        if !(row.lai > 0.
            && row.lai.is_finite()
            && row.cover > 0.
            && row.cover <= 1.
            && (0. ..=1.).contains(&row.interception))
        {
            return Err("invalid orchard observation".into());
        }
        let y = 100. * row.interception;
        let mut predictions = json!({});
        let mut add = |key: String, value: f64| {
            predictions[&key] = json!(value);
            scores.entry(key).or_default().add(value, y);
        };
        add("opaque".into(), 100. * row.cover);
        for (label, k) in [("planting", LAYERED_EXTINCTION), ("orchard", 1.)] {
            for (arm, cover) in [
                ("photo", row.cover),
                ("plan", (row.lai / 3.).min(1.)),
                ("full", 1.),
            ] {
                let limit = exact(row.lai, cover, k);
                let key = format!("{label}_{arm}");
                add(key.clone(), limit);
                for n in [1, 16, 64] {
                    let value = grid(row.lai, cover, k, n)?;
                    add(format!("{key}_{n}"), value);
                }
            }
        }
        rows.push(json!({"observed":row,"predicted_percent":predictions}));
    }
    let mut metrics = json!({});
    for (key, errors) in scores {
        metrics[key] = errors.metrics()?;
    }
    Ok(
        json!({"protocol":"orchard-cover","source":"https://doi.org/10.3390/s150202860",
        "data_sha256":checksum(DATA),"units":"pp","stated":{"planting":LAYERED_EXTINCTION,
        "orchard":1.,"leaf_m2_per_crown_m2":3.,"divisions":[1,16,64]},
        "rows":rows,"scores":metrics}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolving_gaps_changes_interception_at_fixed_leaf_area() -> Result<()> {
        // Half-width centered crown. Four divisions put both edges on pixel boundaries.
        for k in [0.5, 1.] {
            let coarse = grid(2., 0.25, k, 1)?;
            let resolved = grid(2., 0.25, k, 4)?;
            assert!((coarse - exact(2., 1., k)).abs() < 1e-9);
            assert!((resolved - exact(2., 0.25, k)).abs() < 1e-9);
            assert!(resolved < coarse);
        }
        Ok(())
    }
}

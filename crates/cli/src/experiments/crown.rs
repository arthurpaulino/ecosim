//! Transfer an overstory PAR coefficient using litterfall LAI from a different site.
use super::*;
use crate::leaf_evaluation::Errors;
use ecosim::{Metres, Tick, living::Run};
use serde::Deserialize;
pub(super) const DATA: &[u8] =
    include_bytes!("../../../../data/observations/cutini-oak-transmission.csv");
const SOURCE: &str = "https://www.afs-journal.org/articles/forest/pdf/1996/02/AFS_0003-4312_1996_53_2-3_ART0038.pdf#page=6";
const SCENE: &[u8] = include_bytes!("../../../../data/crown-overlap.json");
// Cutini (1996), p. 598. All supplied litterfall LAI belongs to the overstory.
const SENSOR_HEIGHT_M: f64 = 1.30;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plot {
    pub(super) site: String,
    pub(super) treatment: String,
    pub(super) litterfall_lai: f64,
    pub(super) par_transmitted: f64,
    pub(super) par_sd: f64,
}
pub(super) fn optical_column(lai: f64, k: f64, origin: &str, height_m: f64) -> Result<Value> {
    let mut scene: Value = serde_json::from_slice(SCENE)?;
    let grid = json!({"columns":1,"rows":1,"width_m":1.});
    scene["crown_light"]["grid"] = grid.clone();
    scene["crown_light"]["extinction"] = json!(k);
    scene["crown_light"]["provenance"] = json!(origin);
    let env = &mut scene["environment"];
    env["grid"] = grid;
    env["capacity_m"] = json!([1.]);
    env["initial_water_m"] = json!([0.5]);
    env["wall"] = Value::Null;
    scene.as_object_mut().unwrap().remove("soil_profile");
    scene["events"] = json!([]);
    let initial_leaf = scene["organ_allocation"]["initial"]["leaf_fraction"]
        .as_f64()
        .ok_or("missing fixture fraction")?;
    scene["organ_allocation"]["leaf_m2_per_mol_leaf_c"] = json!(lai / initial_leaf);
    scene["organ_allocation"]["one_sided_leaf_m2_per_crown_m2"] = json!(lai);
    scene["plants"] = json!([{"id":1,"form":"tree","east_m":0.5,"north_m":0.5,"height_m":height_m,"structural_mol_c":1.,"reserve_mol_c":0.}]);
    Ok(scene)
}
fn column(lai: f64, k: f64, origin: &str) -> Result<(f64, String, String)> {
    let mut scene = optical_column(lai, k, origin, SENSOR_HEIGHT_M + 1.)?;
    // Cutini reports a fraction. One unit of homogeneous incident light is the denominator.
    let forcing = &mut scene["environment"]["forcing"][0];
    forcing["direct_normal_ppfd"] = json!(0.);
    forcing["diffuse_horizontal_ppfd"] = json!(1.);
    let mut run = Run::from_json(&serde_json::to_vec(&scene)?)?;
    let at = Tick(run.state().at.0 + run.step_seconds());
    let profile = run.crown_profile(Metres(0.5), Metres(0.5), &[Metres(SENSOR_HEIGHT_M)])?;
    let transmission = profile.readings[0].ppfd / profile.open_ppfd;
    let state = run.seek(at)?;
    Ok((transmission, state.hash()?, run.manifest_hash()?))
}
pub(super) fn fit(source: &[&Plot]) -> Result<f64> {
    let xx = source.iter().map(|p| p.litterfall_lai.powi(2)).sum::<f64>();
    let xy = source
        .iter()
        .map(|p| -p.litterfall_lai * p.par_transmitted.ln())
        .sum::<f64>();
    let k = xy / xx;
    if !k.is_finite() || k <= 0. {
        return Err("invalid source canopy measurements".into());
    }
    Ok(k)
}
pub(crate) fn report() -> Result<Value> {
    let plots = csv::Reader::from_reader(DATA)
        .deserialize()
        .collect::<std::result::Result<Vec<Plot>, _>>()?;
    let mut sites = vec![];
    let mut comparisons = vec![];
    for site in ["Valsavignone", "Caselli"] {
        let (targets, source): (Vec<_>, Vec<_>) = plots.iter().partition(|p| p.site == site);
        if source.len() != 2 || targets.len() != 2 {
            return Err("incomplete site pairs".into());
        }
        let k = fit(&source)?;
        let mean = source.iter().map(|p| p.par_transmitted).sum::<f64>() / source.len() as f64;
        let mut transferred = Errors::default();
        let mut ideal = Errors::default();
        let mut constant = Errors::default();
        let mut matched = Errors::default();
        let mut rows = vec![];
        for p in targets {
            let (prediction, state, manifest) = column(
                p.litterfall_lai,
                k,
                &format!(
                    "Cutini 1996, Tables IV and V, training site {}. Equal weight for the control and thinned means. {}",
                    source[0].site, SOURCE
                ),
            )?;
            let (horizontal, _, _) = column(
                p.litterfall_lai,
                1.,
                "Monsi and Saeki ideal horizontal leaves",
            )?;
            let control = source
                .iter()
                .find(|s| s.treatment == p.treatment)
                .ok_or("missing source comparison")?
                .par_transmitted;
            transferred.add(prediction, p.par_transmitted);
            ideal.add(horizontal, p.par_transmitted);
            constant.add(mean, p.par_transmitted);
            matched.add(control, p.par_transmitted);
            rows.push(json!({"treatment":p.treatment,"input_litterfall_lai":p.litterfall_lai,"observed_transmission":p.par_transmitted,
                "reported_par_sd":p.par_sd,"predicted":prediction,"signed_error":prediction-p.par_transmitted,
                "horizontal":horizontal,"source_mean":mean,"matched_treatment":control,"state_sha256":state,"manifest_sha256":manifest}));
        }
        comparisons.push(json!({"target":format!("Overstory PAR, {site}"),"units":"fraction","support":"one held site, two rounded treatment means, measured litterfall LAI","model":transferred.metrics()?,
          "baselines":{"horizontal":ideal.metrics()?,"training_mean":constant.metrics()?,"matched_treatment":matched.metrics()?}}));
        sites.push(json!({"target":site,"training_site":source[0].site,"training_extinction":k,"rows":rows}));
    }
    Ok(
        json!({"protocol":"oak-conditional-transmission","sensor_height_m":SENSOR_HEIGHT_M,"status":"experimental geographic transfer conditional on measured overstory LAI","data_sha256":ecosim::checksum(DATA),
      "scorer_sha256":ecosim::checksum(include_bytes!("crown.rs")),"source":SOURCE,"sites":sites,"comparisons":comparisons}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_only_fit_and_engine_optical_depth() -> Result<()> {
        let p = Plot {
            site: "source".into(),
            treatment: "control".into(),
            litterfall_lai: 2.,
            par_transmitted: (-1.4_f64).exp(),
            par_sd: 0.,
        };
        let k = fit(&[&p])?;
        assert!((k - 0.7).abs() < 1e-12);
        assert!((column(3., k, "numerical test")?.0 - (-2.1_f64).exp()).abs() < 1e-12);
        Ok(())
    }
}

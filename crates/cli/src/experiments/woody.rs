//! Across-study comparison using published seedling treatment means.
use super::*;
use ecosim::living::Run;

use crate::species::NATIVE as PROFILES;
const TARGETS: &str = include_str!("../../../../data/observations/trema-seedling-light.csv");

fn traits(curve: LeafResponse) -> Result<[f64; 3]> {
    // Locate the compensation point within the calibration study's chamber PPFD range.
    let (mut lo, mut hi) = (0., 1900.);
    if curve.evaluate(hi)?.net_umol_co2_m2_s <= 0. {
        return Err("no finite compensation point in chamber range".into());
    }
    for _ in 0..64 {
        let mid = (lo + hi) / 2.;
        if curve.evaluate(mid)?.net_umol_co2_m2_s < 0. {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok([
        curve.quantum_yield_mol_co2_per_mol_photons,
        (lo + hi) / 2.,
        curve.evaluate(0.)?.net_umol_co2_m2_s,
    ])
}

pub(super) fn report() -> Result<Value> {
    let garden = Run::from_json(PROFILES)?;
    let trema = crate::species::trema(&garden)?;
    let predicted = traits(trema.response()?)?;
    let baseline = traits(frozen_leaf()?)?;
    let mut rows = vec![];
    let mut model_errors: [Errors; 3] = Default::default();
    let mut baseline_errors: [Errors; 3] = Default::default();
    let names = [
        "initial quantum yield",
        "light compensation",
        "dark net exchange",
    ];
    let units = [
        "mol CO₂/mol photons",
        "µmol photons m⁻² s⁻¹",
        "µmol CO₂ m⁻² s⁻¹",
    ];
    for line in TARGETS.lines().skip(1) {
        let mut split = line.split(',');
        let regime = split.next().ok_or("missing light treatment")?;
        let n = split
            .next()
            .ok_or("missing sample size")?
            .parse::<usize>()?;
        let data = split
            .map(str::parse::<f64>)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if data.len() != 6 || n == 0 || !data.iter().all(|v| v.is_finite()) {
            return Err("invalid treatment record".into());
        }
        for i in 0..3 {
            let outcome = data[2 * i];
            model_errors[i].add(predicted[i], outcome);
            baseline_errors[i].add(baseline[i], outcome);
            rows.push(json!({"regime":regime,"seedlings":n,"observable":names[i],"units":units[i],
                "mean":outcome,"se":data[2*i+1],"predicted":predicted[i],"error":predicted[i]-outcome,
                "generic_curve":baseline[i],"generic_error":baseline[i]-outcome}));
        }
    }
    let mut comparisons = vec![];
    for (i, name) in names.iter().enumerate() {
        comparisons.push(json!({"target":format!("Trema {name}"),"units":units[i],
            "support":"two treatment means, three seedlings per treatment in one separate experiment",
            "model":model_errors[i].metrics()?,"baselines":{"generic_curve":baseline_errors[i].metrics()?}}));
    }
    Ok(
        json!({"protocol":"trema-cross-study-light","status":"experimental independent-study transfer; treatments previously inspected",
        "scope":"Compare the frozen 40%-light nursery profile and synthetic default against both growth regimes. No acclimation. Signed dark flux has uptake positive.",
        "training_profile":trema,"fit_input_sha256":ecosim::checksum(PROFILES),"baseline_input_sha256":ecosim::checksum(ecosim::living::DEMO),
        "evaluation_source":"https://doi.org/10.1590/S0100-84042007000300011","projection_sha256":ecosim::checksum(TARGETS.as_bytes()),
        "engine_sha256":garden.component_hashes(),"scoring_sha256":ecosim::checksum(include_bytes!("woody.rs")),
        "rows":rows,"comparisons":comparisons}),
    )
}

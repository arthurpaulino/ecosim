//! Compare a management policy with its parent using the same demographic seed in each pair.
use super::{Result, read_scenario};
use ecosim::{Tick, checksum, comparison::BranchComparison, living::Run};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    scenario: String,
    scenario_sha256: String,
    management_plan: String,
    management_plan_sha256: String,
    fork_utc_s: Tick,
    observe_utc_s: Vec<Tick>,
    demography_seeds: Vec<u64>,
}

pub(super) fn study(path: &Path, bytes: &[u8]) -> Result<Value> {
    let manifest: Manifest = serde_json::from_slice(bytes)?;
    let site = read_scenario(path.with_file_name(&manifest.scenario))?;
    let policy = crate::read_limited(path.with_file_name(&manifest.management_plan), 1024 * 1024)?;
    evaluate(manifest, &site, &policy)
}

fn evaluate(mut plan: Manifest, site: &[u8], policy: &[u8]) -> Result<Value> {
    if plan.format != "paired-demographic-management"
        || checksum(site) != plan.scenario_sha256
        || checksum(policy) != plan.management_plan_sha256
    {
        return Err("demographic management protocol or input checksum mismatch".into());
    }
    let original = Run::from_json(site)?;
    let mut document: Value = serde_json::from_slice(site)?;
    let native_seed = document["demography"]["seed"]
        .as_u64()
        .ok_or("paired demographic management requires an explicit plant demography seed")?;
    plan.demography_seeds.sort_unstable();
    if !(1..=32).contains(&plan.demography_seeds.len())
        || plan
            .demography_seeds
            .windows(2)
            .any(|seeds| seeds[0] == seeds[1])
    {
        return Err("specify one to 32 distinct plant demography seeds".into());
    }
    let start = original.garden().start();
    let end = original.garden().end_exclusive();
    let aligned =
        |t: Tick| start <= t && t <= end && (t.0 - start.0) % original.step_seconds() == 0;
    if !aligned(plan.fork_utc_s)
        || !(1..=128).contains(&plan.observe_utc_s.len())
        || plan
            .observe_utc_s
            .iter()
            .any(|&t| !aligned(t) || t < plan.fork_utc_s)
        || plan
            .observe_utc_s
            .windows(2)
            .any(|times| times[0] >= times[1])
    {
        return Err(
            "observations must be increasing scenario boundaries at or after the fork".into(),
        );
    }
    let mut frequencies = BTreeMap::<i64, BTreeMap<i64, usize>>::new();
    let mut draws = Vec::new();
    for seed in plan.demography_seeds {
        let mut reference = if seed == native_seed {
            Run::from_json(site)?
        } else {
            document["demography"]["seed"] = json!(seed);
            Run::from_json(&serde_json::to_vec(&document)?)?
        };
        reference.seek(plan.fork_utc_s)?;
        let fork_hash = reference.state().hash()?;
        let mut managed = reference.fork(plan.fork_utc_s)?;
        managed
            .plan_change_from_json(policy)
            .and_then(|change| managed.apply_plan_interruptible(change, || false))
            .map_err(|error| format!("demography seed {seed}, management plan: {error}"))?;
        let mut samples = Vec::new();
        for &at in &plan.observe_utc_s {
            reference.seek(at).map_err(|error| {
                format!("demography seed {seed}, reference at {}: {error}", at.0)
            })?;
            managed
                .seek(at)
                .map_err(|error| format!("demography seed {seed}, managed at {}: {error}", at.0))?;
            let pair = BranchComparison::new(&reference, &managed)?;
            let balances = pair.balances()?;
            let stems = &balances.living_stems.stocks["live_stems"];
            // The balance report represents bounded integer inventories exactly.
            *frequencies
                .entry(at.0)
                .or_default()
                .entry(stems.difference as i64)
                .or_default() += 1;
            samples.push(json!({
                "at_utc_s":at, "reference_state_sha256":reference.state().hash()?,
                "managed_state_sha256":managed.state().hash()?, "plot":pair.plot,
                "reference_water_residual_m3":reference.state().budget.water_residual_m3,
                "managed_water_residual_m3":managed.state().budget.water_residual_m3,
                "reference_carbon_residual_mol_c":reference.state().budget.carbon_residual_mol_c,
                "managed_carbon_residual_mol_c":managed.state().budget.carbon_residual_mol_c,
                "living_stems":balances.living_stems, "seed_count_residual":balances.seed_count.map(|b| b.residual),
                "paired_water_residual_m3":balances.water_m3.residual,
                "paired_carbon_residual_mol_c":balances.carbon_mol_c.residual,
                "paired_nitrogen_residual_mg":balances.tracked_nitrogen_mg.map(|b| b.residual)
            }));
        }
        draws.push(
            json!({"demography_seed":seed,"scenario_sha256":reference.input_hash(),
            "fork_state_sha256":fork_hash,"reference_manifest_sha256":reference.manifest_hash()?,
            "managed_manifest_sha256":managed.manifest_hash()?, "observations":samples}),
        );
    }
    Ok(
        json!({"format":plan.format,"status":"experimental sensitivity to plant demographic draws",
        "scenario_sha256":plan.scenario_sha256,"management_plan_sha256":plan.management_plan_sha256,
        "runner_sha256":checksum(include_bytes!("demographic.rs")),
        "model":original.model(),"component_sha256":original.component_hashes(),"comparison_sha256":BranchComparison::code_hash(),
        "balance_sha256":ecosim::living::PlotBalances::code_hash(),
        "fork_utc_s":plan.fork_utc_s,"step_seconds":original.step_seconds(),"draws":draws,
        "managed_minus_reference_stem_frequencies":frequencies}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prescription_marks_the_survivors_of_each_draw() -> Result<()> {
        let mut scene: Value =
            serde_json::from_slice(include_bytes!("../../../../data/stand-classes.json"))?;
        // The pre-existing removal leaves a fractional expected count at the census.
        scene["events"] = serde_json::from_slice(include_bytes!(
            "../../../../data/experiments/thin-one-before-census.json"
        ))?;
        let site = serde_json::to_vec(&scene)?;
        let fork = scene["demography"]["censuses"][0]["at"].as_i64().unwrap();
        let end = scene["environment"]["forcing"][0]["end"].as_i64().unwrap();
        let policy = serde_json::to_vec(&json!({"protocol":"forest-prescription",
            "source":"Remove the broadleaf stems present at this draw's census.",
            "at":end,"census_at":fork,"area_map":{"grid":scene["environment"]["grid"],"rows":[[1,1]]},
            "area_codes":[1],"taxa":{"Synthetic broadleaf class":{}},"fate":"export_whole_plants"}))?;
        let mut plan: Manifest = serde_json::from_slice(include_bytes!(
            "../../../../data/experiments/paired-stand-thinning.json"
        ))?;
        plan.scenario_sha256 = checksum(&site);
        plan.management_plan_sha256 = checksum(&policy);
        plan.fork_utc_s = Tick(fork);
        plan.observe_utc_s = vec![Tick(fork), Tick(end)];
        let report = evaluate(plan, &site, &policy)?;
        let frequencies = &report["managed_minus_reference_stem_frequencies"];
        assert!(frequencies[end.to_string()].as_object().unwrap().len() > 1);
        for draw in report["draws"].as_array().unwrap() {
            let opening = &draw["observations"][0];
            assert_eq!(
                opening["reference_state_sha256"],
                opening["managed_state_sha256"]
            );
            let closing = &draw["observations"][1]["living_stems"];
            // The untreated palms remain, whichever number of broadleaf stems survived.
            assert_eq!(
                closing["stocks"]["live_stems"]["second"],
                scene["plants"][1]["cohort"]["stems"].as_f64().unwrap()
                    * scene["demography"]["censuses"][1]["survival"]
                        .as_f64()
                        .unwrap()
            );
            assert_eq!(closing["residual"], 0.);
        }
        Ok(())
    }
}

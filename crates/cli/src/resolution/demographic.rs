//! Pair demographic draws across reporting grids on the same inventory and forcing.
use super::{Result, Run, Value, cell_widths, json, remap_scene};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn report(bytes: &[u8], seed_list: &str, widths: &[String]) -> Result<Value> {
    let widths = cell_widths(widths)?;
    let mut seeds = BTreeSet::new();
    for entry in seed_list.split(',') {
        if !seeds.insert(entry.parse::<u64>()?) {
            return Err("duplicate demographic seed".into());
        }
    }
    let source = Run::from_json(bytes)?;
    let doc: Value = serde_json::from_slice(bytes)?;
    let original_seed = doc["demography"]["seed"]
        .as_u64()
        .ok_or("scenario needs plant demography")?;
    let grid = source.garden().grid();
    let canopy = source.horizontal_canopy_grid();
    let end = source.garden().end_exclusive();
    let mut grids = Vec::new();
    let mut reference = Vec::new();
    for (index, &width) in widths.iter().enumerate() {
        let mut scene = if width == grid.width_m.0 {
            doc.clone()
        } else {
            let mut converted = remap_scene(&doc, grid, width, false)?;
            if let Some(optical) = canopy {
                converted["canopy_grid"] = serde_json::to_value(optical)?;
            }
            converted
        };
        let mut draws = Vec::new();
        let mut frequency = BTreeMap::<u64, usize>::new();
        for (replicate, &seed) in seeds.iter().enumerate() {
            scene["demography"]["seed"] = json!(seed);
            let mut run = if width == grid.width_m.0 && seed == original_seed {
                Run::from_json(bytes)?
            } else {
                Run::from_json(&serde_json::to_vec(&scene)?)?
            };
            let scenario_hash = run.input_hash().to_owned();
            let manifest = run.manifest_hash()?;
            let s = run.seek(end)?;
            let stand = s
                .height_bands(&[])?
                .pop()
                .expect("one unbounded height band");
            let carbon = stand.structural_mol_c + stand.reserve_mol_c;
            let water = s.budget.transpiration_m3;
            if index == 0 {
                reference.push((stand.stems, carbon, water));
            }
            let (ref_stems, ref_carbon, ref_water) = reference[replicate];
            *frequency.entry(stand.stems).or_default() += 1;
            draws.push(json!({
                "demography_seed":seed, "state_sha256":s.hash()?, "scenario_sha256":scenario_hash,
                "manifest_sha256":manifest, "living_stems":stand.stems, "living_records":stand.records,
                "living_carbon_mol_c":carbon, "transpiration_m3":water,
                "seed_budget":s.seed_budget, "seed_count_residual":s.seed_budget.residual(&s.seed_lots),
                "water_residual_m3":s.budget.water_residual_m3, "carbon_residual_mol_c":s.budget.carbon_residual_mol_c,
                "minus_finest_same_seed":{"living_stems":i128::from(stand.stems)-i128::from(ref_stems),
                    "living_carbon_mol_c":carbon-ref_carbon,"transpiration_m3":water-ref_water}
            }));
        }
        grids.push(json!({"width_m":width, "living_stem_frequencies":frequency, "draws":draws}));
    }
    Ok(json!({"format":"paired-demographic-resolution",
        "status":"numerical sensitivity to the plant demography seed and landscape grid",
        "frequency_support":"Number of specified seeds giving each closing whole-plot stem count. Forcing, demographic probabilities and the opening inventory are shared across realizations.",
        "source_sha256":source.input_hash(),"component_sha256":source.component_hashes(),
        "runner_sha256":ecosim::checksum(include_bytes!("demographic.rs")),
        "remapper_sha256":ecosim::checksum(include_bytes!("../resolution.rs")),
        "start_utc_s":source.garden().start(),"end_utc_s":end,"step_seconds":source.step_seconds(),
        "native_landscape_grid":grid,"native_soil_grid":source.soil_property_grid(),
        "soil_property_treatment":if source.physical_soil_axes().is_some() {"retained native map"} else {"area-averaged to landscape grid"},
        "fixed_horizontal_canopy_grid":canopy,"crown_light_grid":doc["crown_light"]["grid"],
        "reference_width_m":widths[0],"grids":grids}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demographic_variation_is_paired_across_soil_grids() -> Result<()> {
        let mut scene: Value =
            serde_json::from_slice(include_bytes!("../../../../data/stand-classes.json"))?;
        // A fractional expected count exercises the cohort's existing stochastic rounding.
        scene["demography"]["censuses"][0]["survival"] = json!(1. / 3.);
        let bytes = serde_json::to_vec(&scene)?;
        let widths = ["0.5".into(), "1".into()];
        let result = report(&bytes, "0,1,2,3,4,5,6,7", &widths)?;
        assert_eq!(result, report(&bytes, "7,6,5,4,3,2,1,0", &widths)?);
        let native = &result["grids"][1];
        assert!(native["living_stem_frequencies"].as_object().unwrap().len() > 1);
        let mut original = Run::from_json(&bytes)?;
        let end = original.garden().end_exclusive();
        let original_draw = &native["draws"][7];
        assert_eq!(original_draw["scenario_sha256"], original.input_hash());
        assert_eq!(original_draw["state_sha256"], original.seek(end)?.hash()?);
        for sample in native["draws"].as_array().unwrap() {
            let paired = &sample["minus_finest_same_seed"];
            assert_eq!(paired["living_stems"], 0);
            // Native roots and foliage keep their physical support under this refinement.
            for (field, unit_scale) in [("living_carbon_mol_c", 1.), ("transpiration_m3", 1e-6)] {
                let value = sample[field].as_f64().unwrap().abs().max(unit_scale);
                assert!(paired[field].as_f64().unwrap().abs() < 1e-10 * value);
            }
        }
        assert!(report(&bytes, "7,7", &widths).is_err());
        Ok(())
    }
}

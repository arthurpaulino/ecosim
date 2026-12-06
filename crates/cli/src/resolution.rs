//! Uniform-grid sensitivity experiment on a fixed physical plot.
pub(super) mod demographic;
use ecosim::{
    CellId, Grid, Metres,
    living::{Action, Event, Run},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Instant};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn cell_area_m2(width: f64) -> Value {
    let area = width * width;
    // Existing reports encode whole square metres as JSON integers.
    if area.fract() == 0. && area < u64::MAX as f64 {
        json!(area as u64)
    } else {
        json!(area)
    }
}

// Compare closing volumes on the reporting grid. Each reference cell contributes
// water in proportion to its intersecting area, including on non-nested grids.
fn soil_comparison(
    reference: &Grid,
    reference_water: &[f64],
    grid: &Grid,
    water: &[f64],
    bottoms_m: &[f64],
) -> Result<Vec<Value>> {
    let source_cells = reference.cells()?;
    let target_cells = grid.cells()?;
    let layers = bottoms_m.len().max(1);
    if reference_water.len() != layers * source_cells || water.len() != layers * target_cells {
        return Err("soil comparison requires matching horizons over both reporting grids".into());
    }
    let mut surplus = vec![0.; layers];
    let mut deficit = vec![0.; layers];
    let mut max_range = vec![0_f64; layers];
    let source_area = reference.width_m.0.powi(2);
    for cell in 0..target_cells {
        let parts = grid.overlaps(CellId(cell as u32), reference)?;
        for layer in 0..layers {
            let mut projected = 0.;
            let mut min = f64::INFINITY;
            let mut max = f64::NEG_INFINITY;
            for part in &parts {
                let volume = reference_water[layer * source_cells + part.target.0 as usize];
                projected += volume * part.target_fraction;
                min = min.min(volume);
                max = max.max(volume);
            }
            let delta = water[layer * target_cells + cell] - projected;
            surplus[layer] += delta.max(0.);
            deficit[layer] += (-delta).max(0.);
            max_range[layer] = max_range[layer].max((max - min) / source_area);
        }
    }
    Ok((0..layers).map(|layer| json!({
        "layer":layer,"bottom_m":bottoms_m.get(layer),
        "excess_over_reference_m3":surplus[layer],"shortfall_from_reference_m3":deficit[layer],
        "max_reference_storage_depth_range_within_cell_m":max_range[layer],
    })).collect())
}

fn remap_layer(layer: &mut Value, source: &Grid, target: &Grid) -> Result<()> {
    for field in ["initial_water_m", "capacity_m"] {
        let depths: Vec<f64> = serde_json::from_value(layer[field].clone())?;
        let mut dest = vec![0.; target.cells()?];
        for (i, depth) in depths.into_iter().enumerate() {
            for part in source.overlaps(CellId(i as u32), target)? {
                dest[part.target.0 as usize] += depth * part.target_fraction;
            }
        }
        layer[field] = serde_json::to_value(dest)?;
    }

    Ok(())
}

fn remap(doc: &Value, source: &Grid, width: f64, average_soil: bool) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&remap_scene(
        doc,
        source,
        width,
        average_soil,
    )?)?)
}

fn remap_scene(doc: &Value, source: &Grid, width: f64, average_soil: bool) -> Result<Value> {
    let target = Grid {
        columns: (source.width_m.0 * f64::from(source.columns) / width).round() as u32,
        rows: (source.width_m.0 * f64::from(source.rows) / width).round() as u32,
        width_m: Metres(width),
    };
    target.cells()?;
    if !source.same_extent(&target) {
        return Err("requested grid does not tile the plot".into());
    }
    let mut mapped = doc.clone();
    let soil_grid: Grid = serde_json::from_value(doc["environment"]["grid"].clone())?;
    let retain = doc["physical_soil"].is_object() && !average_soil;
    if soil_grid.width_m.0 != target.width_m.0 && doc["topsoil_turnover"].is_object() {
        return Err(
            "new soil grid requires reassignment of the opening active topsoil cell inventories"
                .into(),
        );
    }
    if !retain
        && soil_grid.width_m.0 != target.width_m.0
        && doc["initial_soil_surveys"]
            .as_array()
            .is_some_and(|groups| !groups.is_empty())
    {
        return Err("changing the surveyed soil-property grid requires new spatial assignments; a physical soil layout can retain the native grid".into());
    }
    if retain {
        mapped["physical_soil"]["landscape_grid"] = serde_json::to_value(&target)?;
    } else {
        if let Some(layout) = mapped
            .get_mut("physical_soil")
            .and_then(Value::as_object_mut)
        {
            layout.remove("landscape_grid");
        }
        mapped["environment"]["grid"] = serde_json::to_value(&target)?;
        remap_layer(&mut mapped["environment"], &soil_grid, &target)?;
    }
    if let Some(layers) = mapped
        .pointer_mut("/soil_profile/lower")
        .and_then(Value::as_array_mut)
    {
        if !retain {
            for layer in layers {
                remap_layer(layer, &soil_grid, &target)?;
            }
        }
        if !doc["physical_soil"].is_object()
            && doc["root_share_grid"].is_null()
            && width != source.width_m.0
        {
            mapped["root_share_grid"] = serde_json::to_value(source)?;
        }
    }

    let mut events: Vec<Event> = serde_json::from_value(doc["events"].clone())?;
    if !events
        .iter()
        .any(|e| matches!(e.action, Action::Irrigate { .. }))
    {
        // No watering action depends on a cell ID of the grid being replaced.
        return Ok(mapped);
    }
    events.sort_by_key(|e| (e.at.0, e.sequence));
    let mut irrigation_cells = BTreeMap::new();
    let mut next_area = 0_u32;
    for event in &mut events {
        let Action::Irrigate { cell, volume_m3 } = event.action else {
            continue;
        };
        // Keep the date and sequence of the whole application on every grid.
        event.action =
            if let Some(layout) = mapped.get_mut("physical_soil").filter(|v| v.is_object()) {
                let areas = layout["irrigation_areas"]
                    .as_object_mut()
                    .ok_or("missing irrigation areas")?;
                let area = match irrigation_cells.get(&cell.0) {
                    Some(&id) => id,
                    None => {
                        while areas.contains_key(&next_area.to_string()) {
                            next_area = next_area
                                .checked_add(1)
                                .ok_or("irrigation area IDs exhausted")?;
                        }
                        let x = cell.0 % source.columns;
                        let y = cell.0 / source.columns;
                        let w = source.width_m.0;
                        areas.insert(
                            next_area.to_string(),
                            json!({
                                "west_m":f64::from(x)*w,"east_m":f64::from(x+1)*w,
                                "south_m":f64::from(y)*w,"north_m":f64::from(y+1)*w
                            }),
                        );
                        irrigation_cells.insert(cell.0, next_area);
                        next_area
                    }
                };
                Action::IrrigateArea { area, volume_m3 }
            } else {
                Action::IrrigateFootprint {
                    grid: source.clone(),
                    cell,
                    volume_m3,
                }
            };
    }
    mapped["events"] = serde_json::to_value(events)?;
    Ok(mapped)
}

pub(super) fn export_grid(bytes: &[u8], width: f64) -> Result<()> {
    let source = Run::from_json(bytes)?;
    if source.garden().grid().width_m.0 == width {
        std::io::Write::write_all(&mut std::io::stdout().lock(), bytes)?;
        return Ok(());
    }
    let scenario = remap(
        &serde_json::from_slice(bytes)?,
        source.garden().grid(),
        width,
        false,
    )?;
    Run::from_json(&scenario)?;
    println!("{}", std::str::from_utf8(&scenario)?);
    Ok(())
}

fn cell_widths(requested: &[String]) -> Result<Vec<f64>> {
    let widths = if requested.is_empty() {
        vec![1., 2., 5., 10.]
    } else {
        requested
            .iter()
            .map(|s| s.parse::<f64>())
            .collect::<std::result::Result<Vec<_>, _>>()?
    };
    if widths.iter().any(|w| !w.is_finite() || *w <= 0.) || widths.windows(2).any(|p| p[0] >= p[1])
    {
        return Err(
            "cell widths must be positive, finite and strictly increasing in metres".into(),
        );
    }
    Ok(widths)
}

pub(super) fn study(bytes: &[u8], average_soil: bool, requested_widths: &[String]) -> Result<()> {
    let source = Run::from_json(bytes)?;
    let doc: Value = serde_json::from_slice(bytes)?;
    let soil_grid: Grid = serde_json::from_value(doc["environment"]["grid"].clone())?;
    let retained = !average_soil && doc["physical_soil"].is_object();
    let root_grid =
        (doc["soil_profile"].is_object() && !doc["physical_soil"].is_object()).then(|| {
            doc.get("root_share_grid")
                .filter(|g| !g.is_null())
                .unwrap_or(&doc["environment"]["grid"])
        });
    let grid = source.garden().grid();
    let end = source.garden().end_exclusive();
    let mut rows = Vec::new();
    let mut finest = None;
    let widths = cell_widths(requested_widths)?;
    for &width in &widths {
        let scenario =
            if width == grid.width_m.0 && (retained || soil_grid.width_m.0 == grid.width_m.0) {
                bytes.to_vec()
            } else {
                remap(&doc, grid, width, average_soil)?
            };
        let mut run = Run::from_json(&scenario)?;
        let reporting_grid = run.garden().grid().clone();
        let cells = reporting_grid.cells()?;
        let bottoms_m = run.layer_bottoms_m().to_vec();
        let canopy_grid = run.horizontal_canopy_grid().cloned();
        let manifest = run.manifest_hash()?;
        let clock = Instant::now();
        let s = run.seek(end)?;
        let elapsed = clock.elapsed().as_secs_f64();
        let carbon = s.stored_carbon_mol();
        let water = s.soil_m3.iter().sum::<f64>();
        let (ref_c, ref_w, ref_grid, ref_soil) = finest
            .get_or_insert_with(|| (carbon, water, reporting_grid.clone(), s.soil_m3.clone()));
        let mut row = json!({
            "cell_area_m2":cell_area_m2(width), "cells":cells, "soil_stores":s.physical_water_m3.as_ref().unwrap_or(&s.soil_m3).len(), "integration_seconds":elapsed,
            "stored_mol_c":carbon, "soil_m3":water, "delta_stored_mol_c":carbon-*ref_c,
            "delta_soil_m3":water-*ref_w, "budget":s.budget, "state_sha256":s.hash()?,
            "soil_comparison":soil_comparison(ref_grid, ref_soil, &reporting_grid, &s.soil_m3, &bottoms_m)?,
            "living_stand":s.height_bands(&[])?.pop(),
            "manifest_sha256":manifest, "scenario_sha256":ecosim::checksum(&scenario),
            "plants":s.plants.iter().map(|p| json!({"id":p.id,"received_m3":p.received_m3,"unmet_m3":p.unmet_m3})).collect::<Vec<_>>()
        });
        if let Some(grid) = canopy_grid {
            row["horizontal_canopy_grid"] = serde_json::to_value(grid)?;
        }
        if let Some(light) = &s.crown_light {
            row["crown_light_grid"] = serde_json::to_value(&light.grid)?;
        }
        if s.photons.is_some() {
            row["photon_budget"] = serde_json::to_value(&s.photons)?;
        }
        if s.seed_budget.sown > 0 || s.seed_budget.produced > 0 || doc["demography"].is_object() {
            row["seed_budget"] = serde_json::to_value(&s.seed_budget)?;
            row["naturally_recruited_plant_ids"] = json!(
                s.plants
                    .iter()
                    .filter(|p| p.naturally_recruited)
                    .map(|p| p.id)
                    .collect::<Vec<_>>()
            );
            row["seed_lots"] = serde_json::to_value(&s.seed_lots)?;
            row["seed_count_residual"] = json!(s.seed_budget.residual(&s.seed_lots));
        }
        if !s.fauna.is_empty() {
            row["animal_populations"] = serde_json::to_value(&s.fauna)?;
            row["animal_count_residuals"] = json!(
                s.fauna
                    .iter()
                    .map(|(&id, p)| (id, p.residual()))
                    .collect::<BTreeMap<_, _>>()
            );
        }
        rows.push(row);
    }
    println!(
        "{}",
        crate::report_json(&json!({
            "process_peak_rss_kib":crate::process_peak_rss_kib(),"soil_property_treatment":if retained {"retained native map"} else {"area-averaged to landscape grid"},"native_soil_grid":soil_grid,"root_share_grid":root_grid,
            "format":"uniform-resolution-study","status":"experimental numerical comparison","model":source.model(),"component_sha256":source.component_hashes(),
            "remapper_sha256":ecosim::checksum(include_bytes!("resolution.rs")),"overlap_sha256":ecosim::checksum(include_bytes!("../../engine/src/kernel/spatial.rs")),"source_sha256":source.input_hash(),"start_utc_s":source.garden().start().0,
            "end_utc_s":end.0,"step_seconds":source.step_seconds(),"reference_cell_area_m2":cell_area_m2(widths[0]),"runs":rows
        }))?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const LAYERED: &[u8] = include_bytes!("../../../data/layered-resolution.json");

    #[test]
    fn wide_root_support_preserves_the_pooled_class_under_refinement() -> Result<()> {
        let scene = crate::stand_resolution::scenario("patch-pooled")?;
        let mut native = Run::from_json(&serde_json::to_vec(&scene)?)?;
        let refined = remap(&scene, native.garden().grid(), 1., false)?;
        let mut run = Run::from_json(&refined)?;
        let roots = &run.state().plants[0].root_access;
        assert_eq!(roots.len(), 128);
        assert!(roots.iter().all(|r| r.parts == 1));
        let end = run.garden().end_exclusive();
        let origin = run.garden().start();
        let expected = native.seek(end)?;
        let s = run.seek(end)?;
        assert!((s.budget.transpiration_m3 - expected.budget.transpiration_m3).abs() < 1e-12);
        assert!((s.budget.assimilation_mol_c - expected.budget.assimilation_mol_c).abs() < 1e-12);
        let closing = s.hash()?;
        run.seek(origin)?;
        assert_eq!(run.seek(end)?.hash()?, closing);
        Ok(())
    }

    #[test]
    fn refining_many_rooted_stems_still_obeys_the_plot_work_limit() -> Result<()> {
        let mut scene = crate::stand_resolution::scenario("patch-individuals")?;
        let grid: Grid = serde_json::from_value(scene["environment"]["grid"].clone())?;
        // Each of 65 stems would materialize 4,096 cell accesses.
        let mut extra = scene["plants"][0].clone();
        extra["id"] = json!(65);
        scene["plants"].as_array_mut().unwrap().push(extra);
        let refined = remap(&scene, &grid, 0.125, false)?;
        assert!(matches!(
            Run::from_json(&refined),
            Err(ecosim::Error::Invalid("living root access work limit"))
        ));
        Ok(())
    }

    #[test]
    fn local_water_differences_survive_cancellation_on_non_nested_grids() -> Result<()> {
        let fine = Grid {
            columns: 3,
            rows: 3,
            width_m: Metres(2.),
        };
        let coarse = Grid {
            columns: 2,
            rows: 2,
            width_m: Metres(3.),
        };
        // The west, central and east strips contain 0, 4, and 8 L per fine cell.
        // The western coarse cells cover half a central strip and should hold 3 L
        // each. The eastern cells should hold 15 L each. Exchange 1 L west to east.
        let mut opening = [0., 0.004, 0.008].repeat(3);
        opening.extend([0.004; 9]);
        let closing = [0.002, 0.016, 0.003, 0.015, 0.009, 0.009, 0.009, 0.009];
        let layers = soil_comparison(&fine, &opening, &coarse, &closing, &[0.1, 0.4])?;
        let near =
            |v: &Value, expected: f64| assert!((v.as_f64().unwrap() - expected).abs() < 1e-14);
        near(&layers[0]["excess_over_reference_m3"], 0.001);
        near(&layers[0]["shortfall_from_reference_m3"], 0.001);
        near(
            &layers[0]["max_reference_storage_depth_range_within_cell_m"],
            0.001,
        );
        for key in [
            "excess_over_reference_m3",
            "shortfall_from_reference_m3",
            "max_reference_storage_depth_range_within_cell_m",
        ] {
            near(&layers[1][key], 0.);
        }
        assert_eq!(layers[1]["bottom_m"], 0.4);
        Ok(())
    }

    #[test]
    fn watering_revision_moves_one_whole_application_at_every_resolution() -> Result<()> {
        let mut doc: Value =
            serde_json::from_slice(include_bytes!("../../../data/irrigation-crossover.json"))?;
        let grid: Grid = serde_json::from_value(doc["environment"]["grid"].clone())?;
        doc["canopy_model"] = json!("horizontal-canopy");
        doc["canopy_grid"] = serde_json::to_value(&grid)?;
        let plan = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/experiments/swap-watering.json");
        let at = ecosim::Tick(1718973900);
        let mut native_gain = None;
        for width in [1., 0.5, 0.25] {
            let scenario = if width == 1. {
                serde_json::to_vec(&doc)?
            } else {
                remap(&doc, &grid, width, false)?
            };
            let mut reference = Run::from_json(&scenario)?;
            assert_eq!(
                reference
                    .events()
                    .iter()
                    .map(|e| e.sequence)
                    .collect::<Vec<_>>(),
                [1, 2]
            );
            let mut managed = reference.fork(reference.garden().start())?;
            managed.apply_plan_interruptible(managed.read_plan_change(&plan)?, || false)?;
            let before = reference.seek(at)?;
            let after = managed.seek(at)?;
            let gain = after.plants[1].received_m3 - before.plants[1].received_m3;
            assert!(gain > 0.);
            let expected = *native_gain.get_or_insert(gain);
            assert!((gain - expected).abs() < 1e-14);
            assert!(
                (before.plants[0].received_m3 - after.plants[0].received_m3 - gain).abs() < 1e-14
            );
            for state in [before, after] {
                assert_eq!(state.budget.irrigation_m3, 0.001);
                assert!(state.budget.water_residual_m3.abs() < 1e-14);
                assert!(state.budget.carbon_residual_mol_c.abs() < 1e-12);
            }
        }
        Ok(())
    }

    #[test]
    fn repeated_remap_uses_original_footprint_even_across_partial_overlaps() -> Result<()> {
        let mut doc: Value = serde_json::from_slice(LAYERED)?;
        let grid: Grid = serde_json::from_value(doc["environment"]["grid"].clone())?;
        doc["plants"] = json!([]);
        doc["environment"]["initial_water_m"] = json!(vec![0.; 4]);
        doc["environment"]["capacity_m"] = json!(vec![0.1; 4]);
        doc["environment"]["forcing"][0]["rain_m"] = json!(0.);
        let intermediate: Value = serde_json::from_slice(&remap(&doc, &grid, 2., false)?)?;
        let middle_grid: Grid =
            serde_json::from_value(intermediate["environment"]["grid"].clone())?;
        let mut intermediate_run = Run::from_json(&serde_json::to_vec(&intermediate)?)?;
        let at = intermediate_run.events()[0].at;
        let middle = intermediate_run.seek(at)?;
        // The 5 m application ends halfway across a 2 m bucket in both directions.
        assert!((middle.soil_m3[12] - 0.04 / 25.).abs() < 1e-14);
        let final_bytes = remap(&intermediate, &middle_grid, 1., false)?;
        let mut fine = Run::from_json(&final_bytes)?;
        let state = fine.seek(at)?;
        for (i, v) in state.soil_m3[..100].iter().enumerate() {
            let expected = if i % 10 < 5 && i / 10 < 5 {
                0.04 / 25.
            } else {
                0.
            };
            assert!((v - expected).abs() < 1e-14);
        }
        let mut invalid: Value = serde_json::from_slice(&final_bytes)?;
        invalid["events"][0]["action"]["cell"] = json!(4);
        assert!(Run::from_json(&serde_json::to_vec(&invalid)?).is_err());
        invalid["events"][0]["action"]["cell"] = json!(0);
        invalid["events"][0]["action"]["grid"]["rows"] = json!(3);
        assert!(Run::from_json(&serde_json::to_vec(&invalid)?).is_err());
        Ok(())
    }

    #[test]
    fn dispersal_and_establishment_keep_physical_support_across_grids() -> Result<()> {
        let mut doc: Value = serde_json::from_slice(LAYERED)?;
        let library: Value = serde_json::from_slice(crate::species::NATIVE)?;
        doc["leaf_profiles"] = library["leaf_profiles"].clone();
        doc["events"] =
            serde_json::from_slice(include_bytes!("../../../data/seed-dispersal-plan.json"))?;
        let grid: Grid = serde_json::from_value(doc["environment"]["grid"].clone())?;
        for width in [1., 2., 5., 10.] {
            let mut run = Run::from_json(&remap(&doc, &grid, width, false)?)?;
            let target = run.garden().grid().clone();
            let end = run.garden().end_exclusive();
            let state = run.seek(end)?;
            assert_eq!(state.seed_budget.exported, 5);
            assert_eq!(state.seed_budget.established, 1);
            assert_eq!(state.seed_budget.residual(&state.seed_lots), 0);
            assert_eq!(state.seed_lots.len(), 2);
            for (id, east, count) in [(51, 0.5, 5), (52, 1.5, 9)] {
                let lot = &state.seed_lots[&id];
                assert_eq!((lot.east_m, lot.north_m, lot.count), (east, 0.5, count));
                assert_eq!(lot.parent_lot, Some(42));
                assert_eq!(lot.leaf_profile, Some(1));
                assert_eq!(Some(lot.cell), target.locate(Metres(east), Metres(0.5)));
            }
            let plant = state
                .plants
                .iter()
                .find(|p| p.seed_lot == Some(52))
                .unwrap();
            assert_eq!(
                (plant.east_m, plant.north_m, plant.leaf_profile),
                (1.5, 0.5, Some(1))
            );
            assert!(state.budget.carbon_residual_mol_c.abs() < 1e-10);
        }
        Ok(())
    }

    #[test]
    fn crop_and_carried_seedlings_keep_their_root_footprint_and_photon_supply() -> Result<()> {
        for (input, exported) in [
            (&include_bytes!("../../../data/demography.json")[..], 4),
            (
                &include_bytes!("../../../data/animal-seed-carriage.json")[..],
                3,
            ),
        ] {
            let mut doc: Value = serde_json::from_slice(input)?;
            let source: Grid = serde_json::from_value(doc["environment"]["grid"].clone())?;
            doc["canopy_grid"] = serde_json::to_value(&source)?;
            let mut native = Run::from_json(&serde_json::to_vec(&doc)?)?;
            let end = native.garden().end_exclusive();
            let baseline = native.seek(end)?;
            let middle: Value = serde_json::from_slice(&remap(&doc, &source, 0.5, false)?)?;
            let middle_grid: Grid = serde_json::from_value(middle["environment"]["grid"].clone())?;
            let mut direct = Run::from_json(&remap(&doc, &source, 0.25, false)?)?;
            let mut repeated = Run::from_json(&remap(&middle, &middle_grid, 0.25, false)?)?;
            let state = direct.seek(end)?;
            assert_eq!(state.hash()?, repeated.seek(end)?.hash()?);
            assert_eq!(state.seed_budget.exported, exported);
            assert_eq!(state.seed_budget.residual(&state.seed_lots), 0);
            assert_eq!(
                state
                    .nitrogen
                    .as_ref()
                    .unwrap()
                    .residual_mg_n(&state.plants),
                0
            );
            for p in state.fauna.values() {
                assert_eq!(p.residual(), 0);
            }
            // The deposited lot is at (1.5, 0.5), in the eastern native square.
            // Both the managed and naturally established seedlings draw from its 16 subcells.
            let stores: Vec<_> = (0..4)
                .flat_map(|y| (4..8).map(move |x| (8 * y + x, 1)))
                .collect();
            for id in [3, 4] {
                let p = state.plants.iter().find(|p| p.id.0 == id).unwrap();
                assert_eq!(
                    (p.east_m, p.north_m, p.naturally_recruited),
                    (1.5, 0.5, id == 4)
                );
                assert_eq!(
                    p.root_access
                        .iter()
                        .map(|r| (r.store, r.parts))
                        .collect::<Vec<_>>(),
                    stores
                );
            }
            let photons = state.photons.as_ref().unwrap();
            let reference = baseline.photons.as_ref().unwrap();
            assert!(
                (photons.incident_mol - photons.assigned_to_leaves_mol - photons.unassigned_mol)
                    .abs()
                    < 1e-12
            );
            assert!((photons.incident_mol - reference.incident_mol).abs() < 1e-12);
            assert!(
                (photons.assigned_to_leaves_mol - reference.assigned_to_leaves_mol).abs() < 1e-12
            );
            assert!(
                (state.budget.assimilation_mol_c - baseline.budget.assimilation_mol_c).abs()
                    < 1e-12
            );
        }
        Ok(())
    }

    #[test]
    fn support_grids_must_cover_the_plot_and_match_the_enabled_model() -> Result<()> {
        let mut layers: Value = serde_json::from_slice(LAYERED)?;
        let grid: Grid = serde_json::from_value(layers["environment"]["grid"].clone())?;
        layers["root_share_grid"] = json!({"rows":1,"columns":1,"width_m":1});
        assert!(Run::from_json(&serde_json::to_vec(&layers)?).is_err());
        layers["root_share_grid"] = serde_json::to_value(&grid)?;
        // Two 5 m root footprints each cover 400 quarter-metre cells.
        let refined = Run::from_json(&remap(&layers, &grid, 0.25, false)?)?;
        assert_eq!(refined.state().plants[0].root_access.len(), 800);
        let mut bare: Value = serde_json::from_slice(ecosim::living::DEMO)?;
        bare["canopy_grid"] = bare["environment"]["grid"].clone();
        bare.as_object_mut().unwrap().remove("canopy_model");
        assert!(Run::from_json(&serde_json::to_vec(&bare)?).is_err());
        bare["canopy_model"] = json!("horizontal-canopy");
        assert!(Run::from_json(&serde_json::to_vec(&bare)?).is_ok());
        bare["canopy_grid"]["columns"] = json!(1);
        assert!(Run::from_json(&serde_json::to_vec(&bare)?).is_err());
        let mut physical: Value =
            serde_json::from_slice(include_bytes!("../../../data/physical-roots.json"))?;
        physical["root_share_grid"] = physical["environment"]["grid"].clone();
        assert!(Run::from_json(&serde_json::to_vec(&physical)?).is_err());
        Ok(())
    }

    #[test]
    fn regridding_never_reassigns_extensive_topsoil_stocks_by_cell_number() -> Result<()> {
        let doc: Value =
            serde_json::from_slice(include_bytes!("../../../data/topsoil-turnover.json"))?;
        let grid: Grid = serde_json::from_value(doc["environment"]["grid"].clone())?;
        let same = remap_scene(&doc, &grid, grid.width_m.0, false)?;
        assert_eq!(same["topsoil_turnover"], doc["topsoil_turnover"]);
        assert!(remap_scene(&doc, &grid, grid.width_m.0 / 2., false).is_err());
        Ok(())
    }

    #[test]
    fn regridding_preserves_native_survey_support() -> Result<()> {
        let mut doc: Value =
            serde_json::from_slice(include_bytes!("../../../data/physical-roots.json"))?;
        let grid: Grid = serde_json::from_value(doc["environment"]["grid"].clone())?;
        doc["initial_soil_surveys"] = json!([{
            "source":"synthetic", "observation_period":"origin", "support_note":"one native cell",
            "base_scenario_sha256":"1".repeat(64), "projection_sha256":"2".repeat(64),
            "readings":[{"column":1,"row":0,"layer":0,"sensor_depth_m":0.05,"theta_m3_m3":0.01}]
        }]);
        let mapped = Run::from_json(&remap(&doc, &grid, 5., false)?)?;
        let snapshot = mapped.soil_water_snapshot();
        let soil = snapshot.sample_layer(Metres(2.5), Metres(0.5), 0)?;
        assert!((soil.theta_m3_m3 - 0.01).abs() < 1e-12);
        assert_eq!(snapshot.opening_reading(&soil, 0).unwrap().1.column, 1);
        assert!(remap(&doc, &grid, 5., true).is_err());
        Ok(())
    }

    #[test]
    fn fixed_root_and_irrigation_support_across_landscape_grids() -> Result<()> {
        let d: Value = serde_json::from_slice(include_bytes!("../../../data/physical-roots.json"))?;
        let grid: Grid = serde_json::from_value(d["environment"]["grid"].clone())?;
        for (n, cap, volume) in [(1, 0.025, 0.015), (6, 0.025, 0.015), (6, 0., 0.20)] {
            let mut scene = d.clone();
            scene["plants"].as_array_mut().unwrap().truncate(n);
            scene["events"].as_array_mut().unwrap().truncate(1);
            scene["events"][0]["action"] = json!({"kind":"irrigate","cell":7,"volume_m3":volume});
            if cap > 0. {
                scene["environment"]["capacity_m"] = json!(vec![cap; 25]);
            }
            let mut reference = None;
            for width in [1., 2., 5., 10.] {
                let mut run = Run::from_json(&remap(&scene, &grid, width, true)?)?;
                let end = run.garden().end_exclusive();
                let s = run.seek(end)?;
                assert!(s.budget.water_residual_m3.abs() < 1e-12);
                assert!(s.budget.carbon_residual_mol_c.abs() < 1e-10);
                let values: Vec<f64> = s
                    .plants
                    .iter()
                    .flat_map(|p| {
                        [
                            p.received_m3,
                            p.unmet_m3,
                            p.structural_mol_c,
                            p.reserve_mol_c,
                        ]
                    })
                    .collect();
                let first = reference.get_or_insert_with(|| values.clone());
                for (a, b) in values.iter().zip(first) {
                    assert!((a - *b).abs() < 1e-11);
                }
                if cap == 0. {
                    let b = remap(&scene, &grid, width, false)?;
                    let converted: Value = serde_json::from_slice(&b)?;
                    assert_eq!(converted["environment"], scene["environment"]);
                    let mut retained = Run::from_json(&b)?;
                    let exact = retained.seek(end)?;
                    assert!((exact.budget.drainage_m3 - 0.08).abs() < 1e-12);
                    assert!(exact.budget.water_residual_m3.abs() < 1e-12);
                    let expected = if width <= 2. { 0.08 } else { 0.104 };
                    assert!((s.budget.drainage_m3 - expected).abs() < 1e-12);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn remap_layer_storage_and_root_weights_including_transplants() -> Result<()> {
        let source = Run::from_json(LAYERED)?;
        let grid = source.garden().grid();
        let mut doc: Value = serde_json::from_slice(LAYERED)?;
        let mut specimen = doc["plants"][0].clone();
        specimen["id"] = json!(3);
        doc["events"].as_array_mut().unwrap().push(json!({
            "at":1718973000,"sequence":2,"action":{"kind":"transplant","specimen":specimen}
        }));
        for width in [1., 2., 5., 10.] {
            let bytes = remap(&doc, grid, width, false)?;
            let mut run = Run::from_json(&bytes)?;
            let cells = run.garden().grid().cells()?;
            let depths = run
                .state()
                .soil_m3
                .chunks_exact(cells)
                .map(|l| l.iter().sum::<f64>())
                .collect::<Vec<_>>();
            assert!((depths[0] - 0.05).abs() < 1e-12);
            assert!((depths[1] - 0.2005).abs() < 1e-12);
            let p = &run.state().plants[0];
            let root_weights: Vec<_> = (0..2)
                .map(|layer| {
                    p.root_access
                        .iter()
                        .filter(|root| root.store as usize / cells == layer)
                        .map(|r| u64::from(r.parts))
                        .sum::<u64>()
                })
                .collect();
            assert_eq!(root_weights[0], root_weights[1]);
            if width == 2. {
                // South-west 5 x 5 m source cell covers a 3 x 3 target patch.
                let surface: Vec<_> = p
                    .root_access
                    .iter()
                    .filter(|r| (r.store as usize) < cells)
                    .map(|r| (r.store, r.parts))
                    .collect();
                assert_eq!(
                    surface,
                    [
                        (0, 4),
                        (1, 4),
                        (2, 2),
                        (5, 4),
                        (6, 4),
                        (7, 2),
                        (10, 2),
                        (11, 2),
                        (12, 1)
                    ]
                );
            }
            let end = run.garden().end_exclusive();
            let state = run.seek(end)?;
            assert_eq!(state.plants.len(), 3);
            assert_eq!(
                serde_json::to_value(&state.plants[0].root_access)?,
                serde_json::to_value(&state.plants[2].root_access)?
            );
            assert!((state.budget.irrigation_m3 - 0.04).abs() < 1e-12);
            assert!(state.budget.water_residual_m3.abs() < 1e-12);
        }
        Ok(())
    }
}

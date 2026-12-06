//! Compare stand representations on shared light and contrasting root supports.
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
use ecosim::living::Run;
use serde_json::{Value, json};
const INPUT: &[u8] = include_bytes!("../../../data/stand-classes.json");

pub(crate) fn census(path: &str, at: ecosim::Tick, args: &[String]) -> Result<()> {
    let (bounds, edges) = match args {
        [flag, west, south, east, north, edges @ ..] if flag == "--bounds" => (
            Some(ecosim::living::PlotRect {
                west_m: west.parse()?,
                south_m: south.parse()?,
                east_m: east.parse()?,
                north_m: north.parse()?,
            }),
            edges,
        ),
        [flag, ..] if flag == "--bounds" => {
            return Err("--bounds needs west, south, east and north in metres".into());
        }
        _ => (None, args),
    };
    let edges = edges
        .iter()
        .map(|v| v.parse().map(ecosim::Metres))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut run = Run::load(std::path::Path::new(path))?;
    if at > run.state().at {
        return Err("stand census time is later than the saved cursor".into());
    }
    run.seek(at)?;
    let snapshot = run.stand_snapshot();
    let bands = snapshot.height_bands(&edges, bounds)?;
    let support = match bounds {
        Some(_) => {
            "Living stems whose representative positions lie inside the requested rectangle. West and south included, east and north excluded. Each class contributes all its stems and stocks at its representative height."
        }
        None => {
            "Living stems over the full plot. Each class contributes at its representative height. Bounds are lower inclusive and upper exclusive."
        }
    };
    let mut report = json!({
        "format":"stand-height-census", "at":at, "height_bands":bands,
        "tree_cover":snapshot.tree_cover(bounds)?,
        "state_sha256":run.state().hash()?, "manifest_sha256":run.manifest_hash()?,
        "scenario_sha256":run.input_hash(), "support":support
    });
    if let Some(b) = bounds {
        report["bounds_m"] = json!(b);
    } else if at == run.garden().start() && !run.initial_inventories().is_empty() {
        report["basal_area_by_inventory"] = crate::inventory::opening_basal_areas(&run)?;
    }
    println!("{}", crate::report_json(&report)?);
    Ok(())
}

fn make_fine(coarse: &Value) -> Result<Value> {
    let mut fine = coarse.clone();
    let mut stems = Vec::new();
    for class in coarse["plants"].as_array().ok_or("missing stand classes")? {
        let n = class["cohort"]["stems"]
            .as_u64()
            .ok_or("missing stem count")?;
        if n + stems.len() as u64 > 1024 {
            return Err("individual reference exceeds fixture bounds".into());
        }
        let mut p = class.clone();
        p.as_object_mut().unwrap().remove("cohort");
        for pool in ["structural_mol_c", "reserve_mol_c"] {
            p[pool] = json!(class[pool].as_f64().ok_or("missing class carbon")? / n as f64);
        }
        for _ in 0..n {
            p["id"] = json!(stems.len() + 1);
            stems.push(p.clone());
        }
    }
    fine["plants"] = json!(stems);
    Ok(fine)
}
fn close(scene: &Value) -> Result<Value> {
    let mut run = Run::from_json(&serde_json::to_vec(scene)?)?;
    let end = run.garden().end_exclusive();
    run.seek(end)?;
    let tree_cover = run.stand_snapshot().tree_cover(None)?;
    let s = run.state();
    let energy = s.photons.as_ref().ok_or("missing optical ledger")?;
    let total = s
        .height_bands(&[])?
        .pop()
        .expect("one unbounded height band");
    let retained = s
        .nitrogen
        .iter()
        .flat_map(|n| n.surface.values())
        .map(|p| p.stored_carbon_mol())
        .sum::<f64>();
    Ok(
        json!({"records":total.records,"stems":total.stems,"tree_cover":tree_cover,
        "minimum_reserve_mol_c_per_stem":total.minimum_reserve_mol_c_per_stem,
        "maximum_reserve_mol_c_per_stem":total.maximum_reserve_mol_c_per_stem,
        "minimum_height_m":total.minimum_height_m,"maximum_height_m":total.maximum_height_m,
        "ground_ppfd":s.crown_light.as_ref().map(|light|&light.ground_ppfd),
        "soil_m3":s.soil_m3, "water_residual_m3":s.budget.water_residual_m3,
        "structural_mol_c":total.structural_mol_c, "reserve_mol_c":total.reserve_mol_c,
        "assimilation_mol_c":s.budget.assimilation_mol_c,"transpiration_m3":s.budget.transpiration_m3,
        "harvest_mol_c":s.budget.harvest_mol_c,"retained_surface_mol_c":retained,"carbon_residual_mol_c":s.budget.carbon_residual_mol_c,
        "incident_photons_mol":energy.incident_mol,"assigned_photons_mol":energy.assigned_to_leaves_mol,
        "unassigned_photons_mol":energy.unassigned_mol,"state_sha256":s.hash()?,"manifest_sha256":run.manifest_hash()?}),
    )
}
fn differences(grouped: &Value, fine: &Value) -> Result<Value> {
    let mut difference = json!({});
    for field in [
        "structural_mol_c",
        "reserve_mol_c",
        "assimilation_mol_c",
        "transpiration_m3",
        "assigned_photons_mol",
        "harvest_mol_c",
        "retained_surface_mol_c",
    ] {
        difference[field] = json!(
            grouped[field].as_f64().ok_or("missing group total")?
                - fine[field].as_f64().ok_or("missing fine total")?
        );
    }
    Ok(difference)
}

// The fixture's 64 trees share a canopy cell. Preserve its equal opening root
// weights either within each tree or across two equally numerous groups of trees.
fn root_scenario(representation: &str) -> Result<Value> {
    let mut scene: Value = serde_json::from_slice(INPUT)?;
    scene.as_object_mut().unwrap().remove("demography");
    let mut tree = scene["plants"][0].clone();
    scene["plants"] = json!([tree]);
    if representation == "pooled" {
        return Ok(scene);
    }
    let roots = tree["roots"].clone();
    let count = tree["cohort"]["stems"]
        .as_u64()
        .ok_or("missing tree count")?;
    if count % 2 != 0
        || roots.as_array().map(Vec::len) != Some(2)
        || roots[0]["parts"] != roots[1]["parts"]
    {
        return Err(
            "root comparison requires two equally weighted stores and an even stem count".into(),
        );
    }
    tree["cohort"]["stems"] = json!(count / 2);
    for pool in ["structural_mol_c", "reserve_mol_c"] {
        tree[pool] = json!(tree[pool].as_f64().ok_or("missing opening pool")? / 2.);
    }
    let mut other = tree.clone();
    other["id"] = json!(2);
    tree["roots"] = json!([roots[0]]);
    other["roots"] = json!([roots[1]]);
    scene["plants"] = json!([tree, other]);
    match representation {
        "stratified" => Ok(scene),
        "individuals" => make_fine(&scene),
        _ => Err("root support must be pooled, stratified or individuals".into()),
    }
}

pub(crate) fn scenario(representation: &str) -> Result<Value> {
    let Some(mode) = representation.strip_prefix("patch-") else {
        return root_scenario(representation);
    };
    let mut scene = root_scenario(if mode == "individuals" {
        "stratified"
    } else {
        mode
    })?;
    // Two 8 x 8 m optical cells, each with 32 stems. Keep the same soil
    // stores and total opening leaf and carbon stocks across representations.
    let grid = json!({"columns":2,"rows":1,"width_m":8.});
    scene["environment"]["grid"] = grid.clone();
    scene["environment"]["wall"] = json!({"west_m":0.,"east_m":8.,"north_m":3.5,"height_m":4.});
    scene.as_object_mut().unwrap().remove("canopy_model");
    scene["crown_light"] = json!({"model":"crown-light-grid","grid":grid,"extinction":1.,
        "boundary":"confine_foliage_to_plot","provenance":"Synthetic two-patch comparison at 8 m optical resolution with ideal horizontal foliage."});
    let patch = |west, east| json!({"west_m":west,"east_m":east,"south_m":0.,"north_m":8.});
    for (i, p) in scene["plants"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        let west = 8. * i as f64;
        p["east_m"] = json!(west + 4.);
        p["north_m"] = json!(4.);
        p["cohort"]["foliage_patch"] = patch(west, if mode == "pooled" { 16. } else { west + 8. });
        if i == 1 {
            // The eastern group now stands over its own lower soil store.
            p["roots"][0]["east_cells"] = json!(0);
        }
    }
    if mode == "individuals" {
        scene = make_fine(&scene)?;
        for (i, p) in scene["plants"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            let group = i / 32;
            let local = i % 32;
            p["east_m"] = json!(8. * group as f64 + (local % 8) as f64 + 0.5);
            p["north_m"] = json!(2. * (local / 8) as f64 + 1.);
        }
    }
    Ok(scene)
}

pub(crate) fn report() -> Result<Value> {
    let mut scene: Value = serde_json::from_slice(INPUT)?;
    scene.as_object_mut().unwrap().remove("demography");
    let mut individual = make_fine(&scene)?;
    let fine = close(&individual)?;
    let grouped = close(&scene)?;
    let difference = differences(&grouped, &fine)?;
    let plan = include_bytes!("../../../data/stand-thinning-plan.json");
    scene["events"] = serde_json::from_slice(plan)?;
    // The first 64 IDs represent the tree class, followed by 32 palms.
    // Independent whole-plant operations give a reference for exported and retained totals.
    let at = scene["events"][0]["at"]
        .as_i64()
        .ok_or("missing thinning boundary")?;
    let actions: Vec<_> = (1..=12).map(|id|(id,"remove")).chain((65..=72).map(|id|(id,"incorporate")))
        .enumerate().map(|(i,(plant,kind))| json!({"at":at,"sequence":i+1,"action":{"kind":kind,"plant":plant}})).collect();
    individual["events"] = json!(actions);
    let thinned = close(&scene)?;
    let separate = close(&individual)?;
    let pooled = close(&root_scenario("pooled")?)?;
    let stratified = close(&root_scenario("stratified")?)?;
    let fine_roots = close(&root_scenario("individuals")?)?;
    let patch_pooled = close(&scenario("patch-pooled")?)?;
    let patch_split = close(&scenario("patch-stratified")?)?;
    let patch_individuals = close(&scenario("patch-individuals")?)?;
    Ok(
        json!({"protocol":"stand-size-class-comparison","status":"synthetic resolution experiment","input_sha256":ecosim::checksum(INPUT),
        "foliage_patches":{"support":"Two 8 m optical cells. The western group has shaded foliage and surface water. The eastern group has sunlit foliage and access to the drier lower layer. The pooled class spreads its leaves and root shares across both. The individual reference uses 64 separate crowns.",
        "pooled_minus_individuals":differences(&patch_pooled,&patch_individuals)?,
        "stratified_minus_individuals":differences(&patch_split,&patch_individuals)?,
        "pooled":patch_pooled,"stratified":patch_split,"individuals":patch_individuals},
        "root_support":{"stems":pooled["stems"],"pooled_minus_individuals":differences(&pooled,&fine_roots)?,
        "stratified_minus_individuals":differences(&stratified,&fine_roots)?,
        "pooled":pooled,"stratified":stratified,"individuals":fine_roots,
        "support":"Pooled stems each draw on both stores. Stratified and individual trees each draw on one store, half the stems per store. All share the same aboveground position and opening per-stem stocks."},
        "thinning":{"plan_sha256":ecosim::checksum(plan),"fine":separate,"grouped":thinned,"grouped_minus_fine":differences(&thinned,&separate)?},
        "process_peak_rss_kib":crate::process_peak_rss_kib(),"fine":fine,"grouped":grouped,"grouped_minus_fine":difference,"scope":"Equal within-class sizes, root access, light and proportional water allocation. Mortality omitted in this paired flux test. No equivalence claim for heterogeneous or spatially resolved individuals."}),
    )
}
#[cfg(test)]
mod tests {
    #[test]
    fn keeping_shade_and_soil_access_together_recovers_individual_growth() -> super::Result<()> {
        let r = super::report()?;
        let case = &r["foliage_patches"];
        let fine = &case["individuals"];
        let split = &case["stratified"];
        let pooled = &case["pooled"];
        // Both coarse representations retain the entire study area as foliage
        // support. The located stems resolve gaps between the individual crowns.
        let patch_area = 2. * 8. * 8.;
        for coarse in [split, pooled] {
            assert_eq!(coarse["tree_cover"]["individual_crown_m2"], 0.);
            assert_eq!(
                coarse["tree_cover"]["additional_cohort_support_m2"],
                patch_area
            );
        }
        let resolved = fine["tree_cover"]["individual_crown_m2"].as_f64().unwrap();
        assert!(resolved > 0. && resolved < patch_area);
        assert_eq!(fine["tree_cover"]["additional_cohort_support_m2"], 0.);
        for (run, records) in [(fine, 64), (split, 2), (pooled, 1)] {
            assert_eq!(run["records"], records);
            assert_eq!(run["stems"], 64);
            assert!(run["carbon_residual_mol_c"].as_f64().unwrap().abs() < 1e-12);
            assert!(run["water_residual_m3"].as_f64().unwrap().abs() < 1e-15);
            let photon = |name: &str| run[name].as_f64().unwrap();
            assert!(
                (photon("incident_photons_mol")
                    - photon("assigned_photons_mol")
                    - photon("unassigned_photons_mol"))
                .abs()
                    < 1e-12
            );
        }
        let heights = |run: &serde_json::Value| {
            (
                run["minimum_height_m"].as_f64().unwrap(),
                run["maximum_height_m"].as_f64().unwrap(),
            )
        };
        let (short, tall) = heights(fine);
        assert!(short < tall);
        assert!(
            (heights(split).0 - short).abs() < 1e-12 && (heights(split).1 - tall).abs() < 1e-12
        );
        assert_eq!(heights(pooled).0, heights(pooled).1);
        for difference in case["stratified_minus_individuals"]
            .as_object()
            .unwrap()
            .values()
        {
            assert!(difference.as_f64().unwrap().abs() < 1e-12);
        }
        for cell in 0..2 {
            assert!(
                (split["ground_ppfd"][cell].as_f64().unwrap()
                    - fine["ground_ppfd"][cell].as_f64().unwrap())
                .abs()
                    < 1e-10
            );
        }
        for flow in ["assimilation_mol_c", "transpiration_m3"] {
            assert!(pooled[flow].as_f64().unwrap() > fine[flow].as_f64().unwrap());
        }
        Ok(())
    }
    #[test]
    fn stratifying_by_root_access_recovers_individual_reserves() -> super::Result<()> {
        let r = super::report()?;
        let case = &r["root_support"];
        let fine = &case["individuals"];
        let split = &case["stratified"];
        let pooled = &case["pooled"];
        for (run, records) in [(fine, 64), (split, 2), (pooled, 1)] {
            assert_eq!(run["records"], records);
            assert_eq!(run["stems"], 64);
            assert!(run["carbon_residual_mol_c"].as_f64().unwrap().abs() < 1e-12);
            assert!(run["water_residual_m3"].as_f64().unwrap().abs() < 1e-15);
        }
        let low = "minimum_reserve_mol_c_per_stem";
        let high = "maximum_reserve_mol_c_per_stem";
        assert_eq!(pooled[low], pooled[high]);
        let mean = pooled[low].as_f64().unwrap();
        assert!(fine[low].as_f64().unwrap() < mean && mean < fine[high].as_f64().unwrap());
        for field in [low, high] {
            assert!((fine[field].as_f64().unwrap() - split[field].as_f64().unwrap()).abs() < 1e-14);
        }
        for difference in case["stratified_minus_individuals"]
            .as_object()
            .unwrap()
            .values()
        {
            assert!(difference.as_f64().unwrap().abs() < 1e-12);
        }
        Ok(())
    }
    #[test]
    fn shared_exposures_match_within_floating_reduction_error() {
        let r = super::report().unwrap();
        assert_eq!(r["fine"]["records"], 96);
        assert_eq!(r["grouped"]["records"], 2);
        for error in r["grouped_minus_fine"].as_object().unwrap().values() {
            assert!(error.as_f64().unwrap().abs() < 1e-12);
        }
        let thinning = &r["thinning"];
        assert_eq!(thinning["fine"]["records"], 76);
        assert_eq!(thinning["grouped"]["records"], 2);
        assert_eq!(thinning["grouped"]["stems"], 76);
        for scenario in ["fine", "grouped"] {
            assert!(thinning[scenario]["harvest_mol_c"].as_f64().unwrap() > 0.);
            assert!(
                thinning[scenario]["retained_surface_mol_c"]
                    .as_f64()
                    .unwrap()
                    > 0.
            );
            assert!(
                thinning[scenario]["carbon_residual_mol_c"]
                    .as_f64()
                    .unwrap()
                    .abs()
                    < 1e-12
            );
        }
        for error in thinning["grouped_minus_fine"].as_object().unwrap().values() {
            assert!(error.as_f64().unwrap().abs() < 1e-12);
        }
    }
}

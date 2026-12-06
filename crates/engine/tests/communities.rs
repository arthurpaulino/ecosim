use ecosim::{
    Result, Tick,
    living::{Action, Event, ForestMapMetric, Run, StemFate},
    uptake::PlantId,
};
use serde_json::{Value, json};

const MAPPED: &[u8] = include_bytes!("../../../data/mapped-forest.json");

#[test]
fn forest_composition_separates_age_classes_and_unidentified_neighbors() -> Result<()> {
    let mut site: Value = serde_json::from_slice(MAPPED)?;
    let garden: Value = serde_json::from_slice(include_bytes!("../../../data/layered.json"))?;
    // An unlabeled individual shares the southwest cell with two identified cohorts.
    site["plants"] = json!([garden["plants"][0]]);
    site["plants"][0]["id"] = json!(50);
    let run = Run::from_json(&serde_json::to_vec(&site)?)?;
    let taxon = site["opening_communities"]["communities"][1]["cohorts"][0]["taxon"]
        .as_str()
        .unwrap();
    let map = |metric| run.forest_inventory_map(&metric);
    let richness = map(ForestMapMetric::Richness)?;
    // North has two ages of one taxon in the eastern cell and empty land in the middle.
    assert_eq!(richness.rows_north_to_south[0], [Some(1), Some(0), Some(1)]);
    assert_eq!(richness.rows_north_to_south[1][0], None);
    let present = map(ForestMapMetric::Presence(taxon.into()))?;
    assert_eq!(present.rows_north_to_south[1][0], Some(1));
    let unresolved = map(ForestMapMetric::Presence("unseen taxon".into()))?;
    assert_eq!(unresolved.rows_north_to_south[1][0], None);
    assert_eq!(unresolved.rows_north_to_south[0][1], Some(0));
    Ok(())
}

#[test]
fn a_mapped_planting_retains_location_age_stocks_and_management_through_replay() -> Result<()> {
    let mut run = Run::from_json(MAPPED)?;
    let start = run.garden().start();
    let end = run.garden().end_exclusive();
    let opening = run.community_census()?;
    let mut counts = [0_u64; 6];
    for row in &opening.rows {
        counts[row.cell.0 as usize] += row.stems;
    }
    // The unplanted cell lies on the northern row, between two broadleaf communities.
    assert_eq!(counts, [500, 500, 200, 200, 0, 200]);
    let mixed: Vec<_> = opening.rows.iter().filter(|r| r.cell.0 == 0).collect();
    assert_eq!(mixed.len(), 2);
    assert_ne!(mixed[0].taxon, mixed[1].taxon);
    let ages: Vec<_> = opening.rows.iter().filter(|r| r.cell.0 == 5).collect();
    assert_eq!(ages.len(), 2);
    assert_eq!(ages[0].taxon, ages[1].taxon);
    assert_ne!(ages[0].established_at, ages[1].established_at);
    assert_eq!(run.state().plants[0].id, PlantId(100));
    assert_eq!(run.state().plants[0].cell.0, 0);
    let stock = &run.nursery_stock()[0];
    assert_eq!(
        run.state().plants[0].structural_mol_c,
        stock.structural_mol_c * 400.
    );

    // An explicitly enumerated forest with these same stocks must advance identically.
    let mut explicit: Value = serde_json::from_slice(MAPPED)?;
    explicit
        .as_object_mut()
        .unwrap()
        .remove("opening_communities");
    explicit["plants"] = serde_json::to_value(run.planting_templates())?;
    let mut enumerated = Run::from_json(&serde_json::to_vec(&explicit)?)?;
    let mut branch = run.fork(start)?;
    let remove = 80;
    branch.schedule(Event {
        at: Tick(start.0 + run.step_seconds()),
        sequence: 1,
        action: Action::ThinStems {
            plant: PlantId(100),
            stems: remove,
            fate: StemFate::ExportWholePlants,
        },
    })?;
    assert_eq!(run.seek(end)?.hash()?, enumerated.seek(end)?.hash()?);
    branch.seek(end)?;
    let managed = branch.community_census()?;
    let baseline = run.community_census()?;
    for (actual, reference) in managed.rows.iter().zip(&baseline.rows) {
        let difference = if reference.cell.0 == 0 && reference.taxon == opening.rows[0].taxon {
            u64::from(remove)
        } else {
            0
        };
        assert_eq!(actual.stems + difference, reference.stems);
    }
    let saved = tempfile::tempdir()?;
    let path = saved.path().join("managed.archive");
    branch.save(&path)?;
    let mut replay = Run::load(&path)?;
    assert_eq!(
        replay.community_census()?.state_sha256,
        managed.state_sha256
    );
    replay.seek(start)?;
    assert_eq!(
        replay.community_census()?.state_sha256,
        opening.state_sha256
    );
    Ok(())
}

#[test]
fn invalid_map_cells_stocks_and_id_ranges_fail_at_load() -> Result<()> {
    let original: Value = serde_json::from_slice(MAPPED)?;
    for (path, replacement) in [
        ("/opening_communities/rows_north_to_south/0/1", Value::Null),
        ("/opening_communities/rows_north_to_south/0/1", json!(99)),
        ("/opening_communities/rows_north_to_south/0", json!([0])),
        (
            "/opening_communities/communities/1/cohorts/0/stock_id",
            json!(99),
        ),
        (
            "/opening_communities/communities/1/cohorts/0/stems_per_cell",
            json!(0),
        ),
        ("/opening_communities/first_plant_id", json!(u32::MAX)),
        ("/opening_communities/first_plant_id", json!(1)),
    ] {
        let mut invalid = original.clone();
        *invalid.pointer_mut(path).unwrap() = replacement;
        assert!(
            Run::from_json(&serde_json::to_vec(&invalid)?).is_err(),
            "{path}"
        );
    }
    Ok(())
}

#[test]
fn a_forest_boundary_separates_plantable_ground_inactive_land_and_offsite_exports() -> Result<()> {
    let mut s: Value = serde_json::from_slice(MAPPED)?;
    s["forest_domain"] = json!({"model":"forest-ecoregions","source":"Synthetic six-hectare parcel",
        "grid":s["opening_communities"]["grid"],"rows_north_to_south":[[2,9,2],[0,0,0]],
        "regions":[{"name":"pond","code":9,"active":false},{"name":"upland","code":2,"active":true},{"name":"terrace","code":0,"active":true}]});
    // Keep the northwest cell as active open ground and the pond as unobserved vegetation.
    s["opening_communities"]["rows_north_to_south"][0] = json!([0, null, 20]);
    let mut r = Run::from_json(&serde_json::to_vec(&s)?)?;
    let original = r.manifest_hash()?;
    let start = r.state().at;
    let sow = start.0 + r.step_seconds();
    let disperse = sow + r.step_seconds();
    let mut plan = json!([
        {"at":sow,"sequence":1,"action":{"kind":"sow","lot":1,"form":"tree","east_m":150.,"north_m":150.,"count":6,"mol_c_per_seed":1.}},
        {"at":disperse,"sequence":2,"action":{"kind":"disperse","pulse":{"seed":1,"source_lot":1,"count":6,"provenance":"Three equally weighted routes",
            "landings":[{"lot":3,"weight":1,"east_offset_m":0.,"north_offset_m":0.},{"lot":4,"weight":1,"east_offset_m":100.,"north_offset_m":0.},{"lot":5,"weight":1,"east_offset_m":-100.,"north_offset_m":0.}]}}}
    ]);
    assert!(
        r.schedule_many(serde_json::from_value(plan.clone())?)
            .is_err()
    );
    assert_eq!(original, r.manifest_hash()?);
    plan[0]["action"]["east_m"] = json!(50.);
    r.schedule_many(serde_json::from_value(plan)?)?;
    let st = r.seek(Tick(disperse))?;
    assert_eq!(st.seed_lots[&3].count, 2);
    assert_eq!(st.seed_lots.len(), 1);
    assert_eq!(st.seed_budget.to_inactive_land.as_ref().unwrap().count, 2);
    assert_eq!(st.seed_budget.exported, 2);
    assert_eq!(st.seed_budget.residual(&st.seed_lots), 0);
    let census = r.community_census()?;
    let domain = census.forest_domain.unwrap();
    assert_eq!(
        (domain.active_area_m2, domain.inactive_area_m2),
        (50000., 10000.)
    );
    let counts: Vec<_> = domain.regions.iter().map(|r| (r.code, r.stems)).collect();
    assert_eq!(counts, [(0, 1200), (2, 200), (9, 0)]);
    for bad in [json!([20, 20, 20]), json!([null, null, 20])] {
        s["opening_communities"]["rows_north_to_south"][0] = bad;
        assert!(Run::from_json(&serde_json::to_vec(&s)?).is_err());
    }
    Ok(())
}

#[test]
fn a_surviving_parent_class_funds_seeds_and_recruits_into_an_open_cell() -> Result<()> {
    let mut site: Value = serde_json::from_slice(MAPPED)?;
    site["demography"] = serde_json::from_slice(include_bytes!(
        "../../../data/experiments/forest-regeneration.json"
    ))?;
    let mut run = Run::from_json(&serde_json::to_vec(&site)?)?;
    let start = run.garden().start();
    let end = run.garden().end_exclusive();
    let maturity = Tick(site["demography"]["crops"][0]["at"].as_i64().unwrap());
    let at_release = run.seek(maturity)?;
    let mothers = at_release
        .plants
        .iter()
        .find(|p| p.id == PlantId(100))
        .unwrap()
        .stems();
    let lot = &at_release.seed_lots[&301];
    assert_eq!(lot.count, mothers * 2);
    assert_eq!(lot.maternal_class, Some(PlantId(100)));
    assert!(lot.maternal_plant.is_none());
    run.seek(end)?;
    let census = run.community_turnover(start, end, 0.)?;
    assert_eq!(
        census.totals.closing,
        census.totals.retained + census.totals.newly_present
    );
    assert_eq!(
        census.totals.opening,
        census.totals.retained + census.totals.no_longer_present
    );
    let arrival = census
        .rows
        .iter()
        .find(|r| r.counts.newly_present > 0)
        .unwrap();
    assert_eq!(
        (
            arrival.cell.0,
            arrival.counts.opening,
            arrival.counts.closing
        ),
        (4, 0, u64::from(mothers) / 2)
    );
    assert_eq!(arrival.taxon.as_deref(), Some("Synthetic broadleaf class"));
    assert_eq!(run.state().seed_budget.residual(&run.state().seed_lots), 0);
    assert_eq!(
        run.community_census()?
            .rows
            .iter()
            .find(|r| r.cell.0 == 4)
            .unwrap()
            .taxon,
        arrival.taxon
    );
    // The aggregate reserve would fund whole seeds, but each stem individually lacks the cost.
    site["demography"]["crops"][0]["mol_c_per_seed"] = json!(1.);
    let mut poor = Run::from_json(&serde_json::to_vec(&site)?)?;
    let state = poor.seek(maturity)?;
    assert!(
        state
            .plants
            .iter()
            .find(|p| p.id == PlantId(100))
            .unwrap()
            .reserve_mol_c
            > 2.
    );
    assert_eq!(state.seed_crops[0].realized, 0);
    Ok(())
}

#[test]
fn paired_censuses_distinguish_partial_removal_from_height_crossings() -> Result<()> {
    let mut run = Run::from_json(MAPPED)?;
    let start = run.garden().start();
    let end = run.garden().end_exclusive();
    run.schedule(Event {
        at: Tick(start.0 + run.step_seconds()),
        sequence: 1,
        action: Action::ThinStems {
            plant: PlantId(100),
            stems: 80,
            fate: StemFate::ExportWholePlants,
        },
    })?;
    run.seek(end)?;
    let all = run.community_turnover(start, end, 0.)?.totals;
    assert_eq!(all.no_longer_present, 80);
    assert_eq!(all.newly_present + all.crossed_above + all.crossed_below, 0);
    // Initially no tree reaches two metres. Survivors crossing that threshold are residents.
    let taller = run.community_turnover(start, end, 2.)?.totals;
    assert_eq!(
        taller.opening + taller.newly_present + taller.no_longer_present,
        0
    );
    assert!(taller.crossed_above > 0);
    assert_eq!(taller.closing, taller.crossed_above);
    assert!(run.community_turnover(end, start, 0.).is_err());
    assert!(run.community_turnover(start, end, f64::NAN).is_err());
    Ok(())
}

#[test]
fn mature_source_classes_fund_separate_lots_and_follow_the_management_branch() -> Result<()> {
    let mut site: Value = serde_json::from_slice(MAPPED)?;
    let template: Value = serde_json::from_slice(include_bytes!(
        "../../../data/experiments/forest-regeneration.json"
    ))?;
    let mut crop = template["crops"][0].clone();
    let utc = |date: &str| {
        chrono::DateTime::parse_from_rfc3339(date)
            .unwrap()
            .timestamp()
    };
    let maturity = Tick(utc("2025-02-28T06:00:00Z"));
    let younger = utc("2024-02-29T06:00:00Z");
    // Two co-located broadleaf classes. The younger reaches its first UTC anniversary at release.
    site["environment"]["forcing"][0]["start"] = json!(utc("2025-02-28T00:00:00Z"));
    site["environment"]["forcing"][0]["end"] = json!(utc("2025-03-01T00:00:00Z"));
    site["opening_communities"]["communities"][2]["cohorts"][1]["established_at"] = json!(younger);
    crop["at"] = json!(maturity.0);
    crop["mother"] = json!({
        "taxon": crop.as_object_mut().unwrap().remove("seed_taxon").unwrap(),
        "area":{"west_m":200,"east_m":300,"south_m":0,"north_m":100},
        "minimum_age_years":1, "max_classes":2
    });
    crop["landings"][0] = json!({"lot":400,"east_offset_m":-100,"north_offset_m":100,"weight":1});
    // The same landing slot can refer to different mothers on two branches.
    // Model two generations on known seed reserves to check their identities after lots are consumed.
    let step = site["step_seconds"].as_i64().unwrap();
    let mut child = template["recruitment"][0].clone();
    child["at"] = json!(maturity.0 + step);
    child["lot"] = json!(400);
    child["establishment_probability"] = json!(1);
    let mut next_crop = template["crops"][0].clone();
    next_crop["lot"] = json!(600);
    next_crop["landings"] = json!([]);
    next_crop["mother"] = child["seedling"]["id"].clone();
    next_crop["at"] = json!(maturity.0 + 2 * step);
    next_crop["mol_c_per_seed"] = json!(0.00001);
    let mut grandchild = child.clone();
    grandchild["lot"] = next_crop["lot"].clone();
    grandchild["at"] = next_crop["at"].clone();
    grandchild["seedling"]["id"] = json!(501);
    grandchild["seedling"]["structural_mol_c"] = json!(0.000005);
    site["demography"] = json!({"model":"plant-demography","seed":1,"censuses":[],"crops":[crop,next_crop],"recruitment":[child,grandchild]});
    let open = |site: &Value| Run::from_json(&serde_json::to_vec(site)?);
    let mut undated = site.clone();
    undated["opening_communities"]["communities"][2]["cohorts"][1]["established_at"] = Value::Null;
    let mut just_observed = open(&undated)?;
    assert!(
        just_observed
            .community_census()?
            .rows
            .iter()
            .any(|r| r.cell.0 == 2 && r.established_at.is_none())
    );
    assert_eq!(just_observed.seek(maturity)?.seed_crops.len(), 1);
    // A full observed year supplies a lower bound on the same class's age.
    undated["environment"]["forcing"][0]["start"] = json!(younger);
    let mut observed_year = open(&undated)?;
    assert_eq!(observed_year.seek(maturity)?.seed_crops.len(), 2);
    assert!(
        observed_year
            .community_census()?
            .rows
            .iter()
            .any(|r| r.cell.0 == 2 && r.established_at.is_none())
    );
    let mut reference = open(&site)?;
    let origin = reference.garden().start();
    let mut branch = reference.fork(origin)?;
    let expected: Vec<_> = reference
        .state()
        .plants
        .iter()
        .filter(|p| p.cell.0 == 2)
        .map(|p| (p.id, p.stems(), p.cohort.as_ref().unwrap().established_at))
        .collect();
    assert_eq!(expected.len(), 2);
    let state = reference.seek(maturity)?;
    for ((id, stems, _), crop) in expected.iter().zip(&state.seed_crops) {
        assert_eq!(crop.source_class, Some(*id));
        assert_eq!(crop.realized, stems * 2);
        let landed = &state.seed_lots[&(400 + crop.lot - 300)];
        assert_eq!(landed.maternal_class, Some(*id));
        assert_eq!(landed.cell.0, 4);
    }
    assert_eq!(state.seed_crops.len(), 2);
    // Removing a class before release changes lot occupancy with no change to the source rule.
    branch.schedule(Event {
        at: Tick(maturity.0 - branch.step_seconds()),
        sequence: 1,
        action: Action::Remove {
            plant: expected[0].0,
        },
    })?;
    let after = branch.seek(maturity)?;
    assert_eq!(after.seed_crops.len(), 1);
    assert_eq!(after.seed_lots[&400].maternal_class, Some(expected[1].0));
    assert!(!after.seed_lots.contains_key(&401));
    let path = tempfile::tempdir()?;
    let archive = path.path().join("forest.archive");
    branch.save(&archive)?;
    assert_eq!(Run::load(&archive)?.state().hash()?, branch.state().hash()?);
    let later = Tick(maturity.0 + 2 * step);
    reference.seek(later)?;
    branch.seek(later)?;
    let comparison = ecosim::comparison::BranchComparison::new(&reference, &branch)?;
    let first_generation = comparison.plant(PlantId(500))?.unwrap();
    let second_generation = comparison.plant(PlantId(501))?.unwrap();
    assert_ne!(
        first_generation.reference.unwrap().seed_parent,
        first_generation.managed.unwrap().seed_parent
    );
    assert_eq!(
        second_generation.reference.unwrap().seed_parent,
        second_generation.managed.unwrap().seed_parent
    );
    assert_eq!(
        first_generation.status,
        ecosim::comparison::PlantMatch::DifferentPlanting
    );
    assert_eq!(
        second_generation.status,
        ecosim::comparison::PlantMatch::DifferentPlanting
    );

    site["demography"]["crops"][0]["at"] = json!(maturity.0 - reference.step_seconds());
    let mut older = open(&site)?;
    let eligible = &older
        .seek(Tick(maturity.0 - reference.step_seconds()))?
        .seed_crops;
    assert_eq!(eligible.len(), 1);
    assert_eq!(
        eligible[0].source_class,
        expected
            .iter()
            .find(|p| p.2.is_some_and(|date| date.0 < younger))
            .map(|p| p.0)
    );
    // Underprovisioning, overlapping slots and overflow must reject the input before publication.
    site["demography"]["crops"][0]["at"] = json!(maturity.0);
    site["demography"]["crops"][0]["mother"]["max_classes"] = json!(1);
    assert!(open(&site).is_err());
    site["demography"]["crops"][0]["mother"]["max_classes"] = json!(2);
    site["demography"]["crops"][0]["landings"][0]["lot"] = json!(301);
    assert!(open(&site).is_err());
    site["demography"]["crops"][0]["landings"][0]["lot"] = json!(u32::MAX);
    assert!(open(&site).is_err());
    Ok(())
}

#[test]
fn a_species_map_keeps_unidentified_trees_distinct_from_empty_ground() -> Result<()> {
    let mut run = Run::from_json(include_bytes!("../../../data/layered.json"))?;
    let at = Tick(run.state().at.0 + run.step_seconds());
    run.schedule(Event {
        at,
        sequence: 123,
        action: Action::Remove { plant: PlantId(2) },
    })?;
    run.seek(at)?;
    let all = run.forest_stem_map(None)?;
    let selected = run.forest_stem_map(Some("a surveyed taxon"))?;
    assert_eq!(all.rows_north_to_south, [vec![Some(1), Some(0)]]);
    assert_eq!(selected.rows_north_to_south, [vec![None, Some(0)]]);
    assert_eq!(
        (selected.inactive_cells, selected.unidentified_cells),
        (0, 1)
    );
    assert!(selected.origin.is_none());
    Ok(())
}

#[test]
fn marked_age_band_changes_on_the_calendar_anniversary_and_preserves_unknown_ages() -> Result<()> {
    use ecosim::living::ForestPrescription;
    let utc = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp();
    let mut site: Value = serde_json::from_slice(MAPPED)?;
    let morning = utc("2023-02-28T09:00:00Z");
    let noon = utc("2023-02-28T12:00:00Z");
    site["environment"]["forcing"][0]["start"] = json!(morning);
    site["environment"]["forcing"][0]["end"] = json!(noon + 10800);
    let classes = &mut site["opening_communities"]["communities"][1]["cohorts"];
    classes[0]["established_at"] = json!(utc("2020-02-29T12:00:00Z"));
    classes[1]["established_at"] = Value::Null;
    let mut run = Run::from_json(&serde_json::to_vec(&site)?)?;
    let mut recipe: Value = serde_json::from_slice(include_bytes!(
        "../../../data/experiments/forest-prescription.json"
    ))?;
    recipe.as_object_mut().unwrap().remove("protocol");
    recipe["at"] = json!(noon + 10800);
    recipe["taxa"] = json!({"Synthetic broadleaf class":{"min_years":3,"max_years":3},
        "Synthetic palm class":{"max_years":3}});
    // Resolve a finer grid independently of the opening community raster.
    recipe["area_map"] = json!({"grid":{"columns":6,"rows":4,"width_m":50},
        "rows":[[null,null,null,null,null,null],[null,null,null,null,null,null],
                [null,7,null,null,null,null],[null,null,null,null,null,null]]});
    recipe["census_at"] = json!(morning);
    let initial = run.mark_forest(&serde_json::from_value(recipe.clone())?)?;
    assert_eq!(initial.stems_in_selected_areas, 500);
    assert_eq!(
        (initial.marked_stems, initial.unresolved_age_stems),
        (0, 100)
    );
    let oldest = |r: &Run| {
        r.forest_inventory_map(&ForestMapMetric::Oldest(Some(
            "Synthetic broadleaf class".into(),
        )))
    };
    assert_eq!(oldest(&run)?.rows_north_to_south[1][0], Some(2));
    run.seek(Tick(noon))?;
    recipe["census_at"] = json!(noon);
    let marked = run.mark_forest(&serde_json::from_value(recipe.clone())?)?;
    assert_eq!(
        (marked.marked_stems, marked.unresolved_age_stems),
        (400, 100)
    );
    assert_eq!(oldest(&run)?.rows_north_to_south[1][0], Some(3));
    let all = run.forest_inventory_map(&ForestMapMetric::Oldest(None))?;
    assert_eq!(all.rows_north_to_south[1][0], None);
    recipe["area_map"]["grid"]["width_m"] = json!(51);
    assert!(
        run.mark_forest(&serde_json::from_value::<ForestPrescription>(recipe)?)
            .is_err()
    );
    Ok(())
}

#[test]
fn area_budget_counts_bare_cells_and_keeps_undated_stands_out_of_the_cut() -> Result<()> {
    use ecosim::living::{ForestPrescription, StandStatus};
    let mut site: Value = serde_json::from_slice(MAPPED)?;
    // One undated palm prevents ranking its stand even though only broadleaf stems can be cut.
    site["opening_communities"]["communities"][1]["cohorts"][1]["established_at"] = Value::Null;
    let run = Run::from_json(&serde_json::to_vec(&site)?)?;
    let grid = &site["environment"]["grid"];
    let mut plan = json!({
        "source":"Synthetic stand ages and one-hectare cells",
        "at":run.state().at.0 + run.step_seconds(), "census_at":run.state().at,
        "area_map":{"grid":grid,"rows":[[1,1,1],[1,1,1]]},"area_codes":[1],
        "taxa":{"Synthetic broadleaf class":{}},"fate":"leave_on_site",
        "oldest_first":{"max_area_m2":20000,"stand_map":{"grid":grid,"rows":[[8,8,9],[4,null,null]]}}
    });
    let mark =
        |p: &Value| run.mark_forest(&serde_json::from_value::<ForestPrescription>(p.clone())?);
    let marking = mark(&plan)?;
    let allocation = marking.stand_allocation.unwrap();
    let stands = &allocation.stands;
    assert_eq!(stands.iter().map(|s| s.code).collect::<Vec<_>>(), [9, 8, 4]);
    assert_eq!(stands[0].status, StandStatus::Selected);
    assert_eq!(stands[1].status, StandStatus::ExceedsRemainingArea);
    assert_eq!(stands[1].active_cells, 2);
    assert_eq!(
        stands[1].mean_oldest_years.unwrap() * 2.,
        stands[0].mean_oldest_years.unwrap()
    );
    assert_eq!(stands[2].status, StandStatus::UnknownAge);
    assert!(stands[2].mean_oldest_years.is_none());
    assert_eq!(
        allocation.selected_area_m2,
        grid["width_m"].as_f64().unwrap().powi(2)
    );
    assert_eq!(marking.marked_stems, stands[0].eligible_stems);
    let all_broadleaf: u64 = run
        .community_census()?
        .rows
        .iter()
        .filter(|r| r.taxon.as_deref() == Some("Synthetic broadleaf class"))
        .map(|r| r.stems)
        .sum();
    assert_eq!(
        all_broadleaf,
        stands.iter().map(|s| s.eligible_stems).sum::<u64>()
            + allocation.eligible_stems_without_stand
    );
    plan["area_map"]["rows"][0][1] = json!(2);
    assert!(
        mark(&plan).is_err(),
        "stand 8 crosses the selected management boundary"
    );
    Ok(())
}

#[test]
fn tagged_infill_enters_the_mapped_taxon_once_and_keeps_its_record_on_replay() -> Result<()> {
    let mut baseline = Run::from_json(MAPPED)?;
    let start = baseline.state().at;
    let mut branch = baseline.fork(start)?;
    let plan = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/experiments/tagged-infill.json");
    let events = branch.read_plan(&plan)?;
    let at = events[0].at;
    let Action::Transplant {
        specimen,
        record: Some(record),
    } = &events[0].action
    else {
        panic!("tagged transplant missing");
    };
    let (id, taxon) = (specimen.id, record.taxon.clone().unwrap());
    let imported = specimen.structural_mol_c + specimen.reserve_mol_c;
    branch.schedule_many(events)?;
    assert_eq!(baseline.state().hash()?, branch.state().hash()?);
    branch.seek(at)?;
    baseline.seek(at)?;
    assert!(
        (branch.state().budget.imported_mol_c - baseline.state().budget.imported_mol_c - imported)
            .abs()
            < 1e-12
    );
    let mut expected = baseline.forest_stem_map(Some(&taxon))?.rows_north_to_south;
    *expected[1][0].as_mut().unwrap() += 1;
    assert_eq!(
        branch.forest_stem_map(Some(&taxon))?.rows_north_to_south,
        expected
    );

    let mut recipe: Value = serde_json::from_slice(include_bytes!(
        "../../../data/experiments/forest-prescription.json"
    ))?;
    recipe.as_object_mut().unwrap().remove("protocol");
    recipe["census_at"] = json!(at);
    recipe["taxa"][&taxon] = json!({});
    let marking = branch.mark_forest(&serde_json::from_value(recipe.clone())?)?;
    assert!(
        marking
            .events
            .iter()
            .any(|e| matches!(e.action, Action::ThinStems{plant,stems:1,..} if plant==id))
    );
    recipe["taxa"][&taxon] = json!({"max_years":0});
    let restricted = branch.mark_forest(&serde_json::from_value(recipe)?)?;
    assert_eq!(restricted.unresolved_age_stems, 1);
    assert!(
        !restricted
            .events
            .iter()
            .any(|e| matches!(e.action, Action::ThinStems{plant,..} if plant==id))
    );

    let dir = tempfile::tempdir()?;
    let path = dir.path().join("infill.archive");
    branch.save(&path)?;
    let mut restored = Run::load(&path)?;
    restored.seek(start)?;
    assert!(
        restored
            .state()
            .plants
            .iter()
            .all(|p| p.planting_record.is_none())
    );
    restored.seek(at)?;
    let tree = restored.state().plants.iter().find(|p| p.id == id).unwrap();
    assert_eq!(
        tree.planting_record.as_ref().unwrap().taxon.as_deref(),
        Some(taxon.as_str())
    );
    assert_eq!(
        restored.forest_stem_map(Some(&taxon))?.rows_north_to_south,
        expected
    );
    Ok(())
}

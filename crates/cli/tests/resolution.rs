use serde_json::Value;
use std::process::Command;

#[test]
fn weekly_study_preserves_inputs_and_replays_the_native_grid() {
    let output = Command::new(env!("CARGO_BIN_EXE_nature"))
        .arg("resolution")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let rows = report["runs"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    let mut original = ecosim::living::Run::from_json(ecosim::living::DEMO).unwrap();
    let end = original.garden().end_exclusive();
    let state = original.seek(end).unwrap();
    assert_eq!(rows[1]["state_sha256"], state.hash().unwrap());
    assert_eq!(rows[1]["scenario_sha256"], report["source_sha256"]);
    for (row, area) in rows.iter().zip([1, 4, 25, 100]) {
        assert_eq!(row["cell_area_m2"], area);
        assert_eq!(row["cells"], 100 / area);
        let b = &row["budget"];
        assert!((b["rain_m3"].as_f64().unwrap() - state.budget.rain_m3).abs() < 1e-12);
        assert!((b["irrigation_m3"].as_f64().unwrap() - 0.015).abs() < 1e-14);
        assert!(b["water_residual_m3"].as_f64().unwrap().abs() < 1e-12);
        assert!(b["carbon_residual_mol_c"].as_f64().unwrap().abs() < 1e-10);
        let surface = &row["soil_comparison"][0];
        assert!(surface["bottom_m"].is_null());
        let difference = surface["excess_over_reference_m3"].as_f64().unwrap()
            - surface["shortfall_from_reference_m3"].as_f64().unwrap();
        assert!((difference - row["delta_soil_m3"].as_f64().unwrap()).abs() < 1e-12);
        assert_eq!(
            row["living_stand"]["stems"],
            state.height_bands(&[]).unwrap()[0].stems
        );
    }
}

#[test]
fn submeter_study_reports_produced_seeds_animal_balance_and_actual_optical_grid() {
    let scenario = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/animal-seed-carriage.json");
    let study = |widths: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_nature"))
            .arg("resolution")
            .arg(&scenario)
            .args(widths)
            .output()
            .unwrap()
    };
    let output = study(&["0.25", "0.5", "1"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["root_share_grid"]["columns"], 2);
    assert_eq!(report["reference_cell_area_m2"], 0.0625);
    let rows = report["runs"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for (row, width) in rows.iter().zip([0.25, 0.5, 1.]) {
        assert_eq!(
            row["horizontal_canopy_grid"]["width_m"].as_f64(),
            Some(width)
        );
        assert_eq!(row["seed_budget"]["sown"], 0);
        assert_eq!(row["seed_budget"]["produced"], 11);
        assert_eq!(row["seed_count_residual"], 0);
        assert_eq!(row["naturally_recruited_plant_ids"], serde_json::json!([4]));
        assert_eq!(row["animal_populations"]["8"]["emigrated"], 4);
        assert_eq!(row["animal_count_residuals"]["8"], 0);
    }
    for invalid in [
        &["1", "0.5"][..],
        &["0.5", "0.5"],
        &["0.4"],
        &["NaN"],
        &["0"],
    ] {
        let output = study(invalid);
        assert!(!output.status.success() && output.stdout.is_empty());
    }
}

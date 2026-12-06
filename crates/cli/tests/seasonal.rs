use serde_json::Value;
use std::process::Command;

fn annual_report() -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_nature"))
        .arg("seasonal")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn matched_annual_controls_preserve_empty_reserves_and_reproduce() {
    let report = annual_report();
    let repeated = annual_report();
    assert_eq!(report["results"], repeated["results"]);
    assert_eq!(report["results_sha256"], repeated["results_sha256"]);
    let rows = report["results"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for row in &rows[..2] {
        let cues = row["cues"].as_array().unwrap();
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0]["transfers"][0]["process"], "shed");
        assert!(cues[0]["transfers"][0]["litter_mol_c"].as_f64().unwrap() > 0.);
        let flush = &cues[1]["transfers"][0];
        assert_eq!(flush["process"], "flush");
        assert_eq!(flush["reserve_spent_mol_c"], 0.);
        assert_eq!(flush["leaf_built_mol_c"], 0.);
    }
    assert!(rows[2]["cues"].as_array().unwrap().is_empty());
    for row in rows {
        assert_eq!(row["start_utc_s"], rows[0]["start_utc_s"]);
        assert_eq!(row["end_utc_s"], rows[0]["end_utc_s"]);
        assert!(row["max_abs_carbon_residual_mol_c"].as_f64().unwrap() < 1e-10);
        assert!(row["max_abs_water_residual_m3"].as_f64().unwrap() < 1e-10);
    }
}

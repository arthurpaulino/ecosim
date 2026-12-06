use ecosim::{
    checksum,
    living::{Run, SoilReading, SoilSurvey},
};
use serde_json::Value;
use std::io::Write;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn derive(base: &[u8], csv: &[u8], source: &str, period: &str, support: &str) -> Result<Vec<u8>> {
    let mut table = csv::Reader::from_reader(csv);
    if table
        .headers()?
        .iter()
        .ne(["column", "row", "layer", "sensor_depth_m", "theta_m3_m3"])
    {
        return Err("soil CSV requires column,row,layer,sensor_depth_m,theta_m3_m3".into());
    }
    let readings = table
        .deserialize::<SoilReading>()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let survey = SoilSurvey {
        source: source.into(),
        observation_period: period.into(),
        support_note: support.into(),
        projection_sha256: checksum(csv),
        base_scenario_sha256: checksum(base),
        readings,
    };
    Run::from_json(base)?;
    let mut doc: Value = serde_json::from_slice(base)?;
    doc.as_object_mut()
        .ok_or("expected a living scenario")?
        .entry("initial_soil_surveys")
        .or_insert_with(|| Value::Array(vec![]))
        .as_array_mut()
        .ok_or("expected soil survey list")?
        .push(serde_json::to_value(survey)?);
    let result = serde_json::to_vec_pretty(&doc)?;
    Run::from_json(&result)?;
    Ok(result)
}
pub(crate) fn import(
    base: &[u8],
    csv: &[u8],
    source: &str,
    period: &str,
    support: &str,
) -> Result<()> {
    std::io::stdout()
        .lock()
        .write_all(&derive(base, csv, source, period, support)?)?;
    Ok(())
}

fn archive_observation(archive: &str, at: ecosim::Tick) -> Result<Run> {
    let mut run = Run::load(std::path::Path::new(archive))?;
    if at > run.state().at {
        return Err("soil sample is later than the saved cursor".into());
    }
    run.seek(at)?;
    Ok(run)
}

pub(crate) fn root_zone_water(
    archive: &str,
    at: ecosim::Tick,
    plant: ecosim::uptake::PlantId,
) -> Result<()> {
    let run = archive_observation(archive, at)?;
    let sample = run.soil_water_snapshot().root_zone_water(plant)?;
    let inventory = run.initial_inventories().iter().find_map(|group| {
        let stem = group.stems.iter().find(|stem| stem.plant_id == plant)?;
        Some(serde_json::json!({"source":group.source,"observation_period":group.observation_period,
            "tag":stem.tag,"stock_id":stem.stock_id,"assigned_root_zone":stem.assigned_root_zone,
            "projection_sha256":group.projection_sha256,"base_scenario_sha256":group.base_scenario_sha256}))
    });
    let report = serde_json::json!({"format":"root-zone-water",
        "model":ecosim::living::FOOTPRINT_MODEL,"opening_inventory":inventory,
        "support":"Water stored in the entire prescribed soil volume. Overlapping zones can include the same water.","at_utc_s":at,"plant_id":plant,
        "scenario_sha256":run.input_hash(),"manifest_sha256":run.manifest_hash()?,"state_sha256":run.state().hash()?,
        "extraction_limit":run.soil_water_snapshot().extraction_limit(),"sample":sample});
    println!("{}", crate::report_json(&report)?);
    Ok(())
}

pub(crate) fn sample(
    archive: &str,
    at: ecosim::Tick,
    point: [f64; 2],
    depth: [f64; 2],
) -> Result<()> {
    use ecosim::Metres;
    use serde_json::json;
    let run = archive_observation(archive, at)?;
    let snapshot = run.soil_water_snapshot();
    let sample = snapshot.soil_sample(
        Metres(point[0]),
        Metres(point[1]),
        Metres(depth[0]),
        Metres(depth[1]),
    )?;
    let mut assignments = vec![];
    for group in sample.portions.chunk_by(|a, b| a.layer == b.layer) {
        if let Some((survey, r)) = snapshot.opening_reading(&sample, group[0].layer) {
            assignments.push(json!({"reading":r,"source":survey.source,"observation_period":survey.observation_period,
                "support_note":survey.support_note,"projection_sha256":survey.projection_sha256,"base_scenario_sha256":survey.base_scenario_sha256}));
        }
    }
    println!(
        "{}",
        crate::report_json(&json!({"format":"soil-water-sample","at_utc_s":at,
        "scenario_sha256":run.input_hash(),"manifest_sha256":run.manifest_hash()?,"state_sha256":run.state().hash()?,
        "east_north_m":point,"sample":sample,"opening_assignments":assignments,"extraction_limit":snapshot.extraction_limit()}))?
    );
    Ok(())
}

pub(crate) fn assay(archive: &str, sheet: &str, target: &[String]) -> Result<()> {
    use ecosim::living::TopsoilAssay;
    use serde_json::json;
    let run = Run::load(std::path::Path::new(archive))?;
    let bytes = crate::read_scenario(sheet)?;
    let anchor: TopsoilAssay = serde_json::from_slice(&bytes)?;
    let mut report = json!({"format":"topsoil-assay","status":"experimental; constant untracked background",
        "manifest_sha256":run.manifest_hash()?, "opening_assay_sha256":checksum(&bytes), "anchor":anchor});
    match target {
        [end] => {
            report["projection"] = serde_json::to_value(
                run.project_topsoil_assay(&anchor, ecosim::Tick(end.parse()?))?,
            )?
        }
        [flag, followup] if flag == "--compare" => {
            let bytes = crate::read_scenario(followup)?;
            let closing: TopsoilAssay = serde_json::from_slice(&bytes)?;
            report["comparison"] =
                serde_json::to_value(run.compare_topsoil_assays(&anchor, &closing)?)?;
            report["closing_assay_sha256"] = checksum(&bytes).into();
            report["closing"] = serde_json::to_value(closing)?;
        }
        _ => return Err("expected a target UTC second or --compare CLOSING_ASSAY_JSON".into()),
    }
    println!("{}", crate::report_json(&report)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &[u8] = include_bytes!("../../../data/layered.json");
    const HEADER: &str = "column,row,layer,sensor_depth_m,theta_m3_m3\n";
    fn project(base: &[u8], rows: &str) -> Result<Vec<u8>> {
        derive(
            base,
            format!("{HEADER}{rows}").as_bytes(),
            "test",
            "opening",
            "uniform within assigned horizons",
        )
    }

    #[test]
    fn opening_assignment_overrides_only_selected_stores_and_records_exact_input() {
        use ecosim::Metres;
        let rows = "0,0,0,0.05,0.058\n0,0,1,0.20,0.04\n";
        let scene = project(BASE, rows).unwrap();
        let r = Run::from_json(&scene).unwrap();
        let snapshot = r.soil_water_snapshot();
        let sample = snapshot
            .soil_sample(Metres(0.25), Metres(0.5), Metres(0.05), Metres(0.2))
            .unwrap();
        assert!((sample.water_depth_m - (0.05 * 0.058 + 0.1 * 0.04)).abs() < 1e-15);
        assert_eq!(sample.portions.len(), 2);
        assert_eq!(
            snapshot
                .opening_reading(&sample, 1)
                .unwrap()
                .0
                .base_scenario_sha256,
            checksum(BASE)
        );
        assert_eq!(
            snapshot
                .opening_reading(&sample, 0)
                .unwrap()
                .0
                .projection_sha256,
            checksum(format!("{HEADER}{rows}").as_bytes())
        );
        let next = snapshot
            .soil_sample(Metres(1.), Metres(0.5), Metres(0.), Metres(0.1))
            .unwrap();
        assert_eq!(next.water_depth_m, 0.);
        assert!(snapshot.opening_reading(&next, 0).is_none());
        assert!(project(&scene, "0,0,0,0.05,0.025").is_err());
    }

    #[test]
    fn reject_invalid_support_missing_values_and_impossible_storage() {
        for rows in [
            "",
            "2,0,0,0.05,0.01",
            "0,1,0,0.05,0.01",
            "0,0,2,0.05,0.01",
            "0,0,0,0.20,0.01",
            "0,0,0,0.05,1.2",
            "0,0,0,0.05,-9999",
            "0,0,1,0.20,0.139",
            "0,0,0,0.05,",
            "0,0,0,0.05,NaN",
        ] {
            assert!(project(BASE, rows).is_err(), "{rows}");
        }
        assert!(derive(BASE, b"x,y,z,theta\n0,0,.05,.1", "test", "test", "test").is_err());
        let unlayered = include_bytes!("../../../data/living.json");
        assert!(project(unlayered, "0,0,0,0.05,0.01").is_err());
    }
}

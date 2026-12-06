//! Compare archived predictions with external remeasurements of the opening trees and later tagged transplants.
use crate::leaf_evaluation::Errors;
use ecosim::{
    Tick, checksum,
    living::{Action, Run, dbh_basal_area_m2},
    uptake::PlantId,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HEADER: [&str; 5] = ["at_utc_s", "inventory_source", "tag", "status", "height_m"];

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Alive,
    Dead,
    Unobserved,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Visit {
    at_utc_s: i64,
    inventory_source: String,
    tag: String,
    status: Status,
    height_m: Option<f64>,
    dbh_cm: Option<f64>,
    dbh_height_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stem_diameter: Option<ecosim::living::StemDiameter>,
}

#[derive(Clone)]
struct Entry {
    taxon: Option<String>,
    id: PlantId,
    at: i64,
    height_m: Option<f64>,
    dbh_cm: Option<f64>,
    dbh_height_m: Option<f64>,
    transplant_sequence: Option<u32>,
}

/// Both subtotals use the same tagged stems regardless of simulated survival.
#[derive(Default)]
struct PairedDbh {
    count: usize,
    opening_m2: f64,
    followup_m2: f64,
}

impl PairedDbh {
    fn observe(&mut self, entry: &Entry, visit: &Visit) -> Result<Option<Value>> {
        if entry.dbh_cm.is_none() && visit.dbh_cm.is_none() {
            return Ok(None);
        }
        let mut change_cm = None;
        let exclusion = match (visit.status, entry.dbh_cm, visit.dbh_cm) {
            (Status::Dead, ..) => Some("observed_dead"),
            (Status::Unobserved, ..) => Some("unobserved"),
            (_, _, None) => Some("missing_followup_dbh"),
            (_, None, _) => Some("missing_opening_dbh"),
            _ if entry.dbh_height_m.is_none() || visit.dbh_height_m.is_none() => {
                Some("unknown_measurement_height")
            }
            _ if entry.dbh_height_m != visit.dbh_height_m => Some("different_measurement_heights"),
            (Status::Alive, Some(opening), Some(followup)) => {
                self.opening_m2 += dbh_basal_area_m2(opening)?;
                self.followup_m2 += dbh_basal_area_m2(followup)?;
                if !self.opening_m2.is_finite() || !self.followup_m2.is_finite() {
                    return Err("paired DBH basal area exceeds numeric range".into());
                }
                self.count += 1;
                change_cm = Some(followup - opening);
                None
            }
        };
        Ok(Some(
            json!({"opening_cm":entry.dbh_cm,"opening_height_m":entry.dbh_height_m,
            "followup_cm":visit.dbh_cm,"followup_height_m":visit.dbh_height_m,
            "change_cm":change_cm,"exclusion":exclusion}),
        ))
    }
}

fn compare(mut run: Run, csv: &[u8], source: &str) -> Result<Value> {
    if source.trim().is_empty() {
        return Err("a follow-up census source is required".into());
    }
    let start = run.garden().start().0;
    let cursor = run.state().at.0;
    let mut registry = BTreeMap::new();
    for inventory in run.initial_inventories() {
        for stem in &inventory.stems {
            registry.insert(
                (inventory.source.clone(), stem.tag.clone()),
                Entry {
                    taxon: Some(stem.taxon.clone()),
                    id: stem.plant_id,
                    at: start,
                    height_m: stem.height_m,
                    dbh_cm: stem.dbh_cm,
                    dbh_height_m: stem.dbh_height_m,
                    transplant_sequence: None,
                },
            );
        }
    }
    let initial_count = registry.len();
    for event in run.events().iter().take_while(|e| e.at.0 <= cursor) {
        if let Action::Transplant {
            specimen,
            record: Some(record),
        } = &event.action
        {
            registry.insert(
                (record.source.clone(), record.tag.clone()),
                Entry {
                    taxon: record.taxon.clone(),
                    id: specimen.id,
                    at: event.at.0,
                    height_m: record.measured_height_m,
                    dbh_cm: None,
                    dbh_height_m: None,
                    transplant_sequence: Some(event.sequence),
                },
            );
        }
    }
    let mut dates = BTreeMap::<i64, BTreeMap<PlantId, (Visit, Entry)>>::new();
    for row in crate::inventory::census_rows::<Visit>(csv, &HEADER, &["dbh_cm", "dbh_height_m"])? {
        let (mut visit, diameter) = row?;
        if (diameter.is_some() || visit.dbh_cm.is_some())
            && matches!(visit.status, Status::Unobserved)
        {
            return Err("unobserved stem cannot carry a follow-up diameter".into());
        }
        if visit.dbh_cm.is_some_and(|d| !d.is_finite() || d <= 0.)
            || visit
                .dbh_height_m
                .is_some_and(|h| !h.is_finite() || h <= 0. || visit.dbh_cm.is_none())
        {
            return Err(format!("invalid DBH or measurement height for tag {}", visit.tag).into());
        }
        visit.stem_diameter = diameter;
        let at = visit.at_utc_s;
        if at <= start || at > cursor || (at - start) % run.step_seconds() != 0 {
            return Err(format!("census time {at} must be a covered boundary after the origin and through saved cursor {cursor}").into());
        }
        if visit
            .height_m
            .is_some_and(|h| !h.is_finite() || h <= 0. || !matches!(visit.status, Status::Alive))
        {
            return Err(format!("invalid height or status for tag {}", visit.tag).into());
        }
        let entry = registry
            .get(&(visit.inventory_source.clone(), visit.tag.clone()))
            .ok_or_else(|| {
                format!(
                    "unknown registered tag {:?} in {:?} through the saved cursor",
                    visit.tag, visit.inventory_source
                )
            })?;
        if at <= entry.at {
            return Err(format!(
                "follow-up for tag {} must be after its planting boundary {}",
                visit.tag, entry.at
            )
            .into());
        }
        let id = entry.id;
        if dates
            .entry(at)
            .or_default()
            .insert(id, (visit, entry.clone()))
            .is_some()
        {
            return Err(format!("duplicate census for plant {} at {at}", id.0).into());
        }
    }
    if dates.is_empty() {
        return Err("follow-up CSV has no observations".into());
    }
    let mut censuses = Vec::new();
    for (at, visits) in dates {
        let state = run.seek(Tick(at))?;
        let mut all_model = Errors::default();
        let mut comparable_heights = 0;
        let mut model = Errors::default();
        let mut persistence = Errors::default();
        let mut rows = Vec::with_capacity(visits.len());
        let mut paired_count = 0;
        let mut dbh = PairedDbh::default();
        let mut field_alive = 0;
        let mut field_dead = 0;
        let mut observed_alive_model_absent = 0;
        let mut observed_dead_model_present = 0;
        for (id, (visit, entry)) in visits {
            let initial_height = entry.height_m;
            field_alive += usize::from(matches!(visit.status, Status::Alive));
            field_dead += usize::from(matches!(visit.status, Status::Dead));
            let counterpart = state
                .plants
                .binary_search_by_key(&id, |p| p.id)
                .ok()
                .map(|i| &state.plants[i]);
            let predicted = counterpart.map(|p| p.height_m);
            let mut signed_error = None;
            let model_error = predicted.zip(visit.height_m).map(|(h, observed)| {
                // A reported height is accepted only for a living field stem.
                all_model.add(h, observed);
                comparable_heights += 1;
                h - observed
            });
            let reason = match (visit.status, visit.height_m, initial_height, predicted) {
                (Status::Unobserved, ..) => Some("unobserved"),
                (Status::Dead, ..) => {
                    observed_dead_model_present += usize::from(predicted.is_some());
                    Some("observed_dead")
                }
                (Status::Alive, _, _, None) => {
                    observed_alive_model_absent += 1;
                    Some("model_absent")
                }
                (Status::Alive, None, ..) => Some("missing_followup_height"),
                (Status::Alive, _, None, _) => Some("missing_measured_initial_height"),
                (Status::Alive, Some(h), Some(initial), Some(prediction)) => {
                    model.add(prediction, h);
                    persistence.add(initial, h);
                    signed_error = model_error;
                    paired_count += 1;
                    None
                }
            };
            let mut row = json!({"inventory_source":visit.inventory_source,"tag":visit.tag,"plant_id":id,
                "observed_status":visit.status,"observed_height_m":visit.height_m,"measured_initial_height_m":initial_height,
                "height_basis":counterpart.map(|p|p.height_basis()),"model_present":predicted.is_some(),"predicted_height_m":predicted,"height_exclusion":reason,
                "signed_error_m":signed_error,"model_error_m":model_error});
            if let Some(taxon) = &entry.taxon {
                row["recorded_taxon"] = json!(taxon);
            }
            if let Some(measurements) = dbh.observe(&entry, &visit)? {
                row["dbh"] = measurements;
            }
            if let Some(sequence) = entry.transplant_sequence {
                row["transplant_sequence"] = json!(sequence);
                row["transplanted_at_utc_s"] = json!(entry.at);
            }
            if let Some(diameter) = visit.stem_diameter {
                row["observed_stem_diameter"] = serde_json::to_value(diameter)?;
            }
            rows.push(row);
        }
        let scores = if paired_count > 0 {
            json!({"model":model.metrics()?,"persistence":persistence.metrics()?})
        } else {
            Value::Null
        };
        // A transplant at this visit's boundary first becomes eligible at a later visit.
        let mut eligible = 0;
        let mut modeled = 0_i64;
        for entry in registry.values().filter(|entry| entry.at < at) {
            eligible += 1;
            modeled += i64::from(
                state
                    .plants
                    .binary_search_by_key(&entry.id, |p| p.id)
                    .is_ok(),
            );
        }
        let lower = field_alive as i64;
        let upper = (eligible - field_dead) as i64;
        let all_scores = if comparable_heights == 0 {
            None
        } else {
            Some(all_model.metrics()?)
        };
        let areas = (dbh.count > 0).then(|| json!({"opening_m2":dbh.opening_m2, "followup_m2":dbh.followup_m2, "change_m2":dbh.followup_m2-dbh.opening_m2}));
        censuses.push(json!({"at_utc_s":at,"state_sha256":state.hash()?,"eligible_tag_count":eligible,"not_reported":eligible-rows.len(),
            "tagged_presence":{"modeled":modeled,"field_min":lower,"field_max":upper,
                "model_minus_field_min":modeled-upper,"model_minus_field_max":modeled-lower},
            "paired_living_dbhs":dbh.count,"paired_basal_area":areas,
            "comparable_model_heights":comparable_heights,"all_model_height_scores_m":all_scores,
            "field_alive":field_alive,"field_dead":field_dead,"field_unobserved":rows.len()-field_alive-field_dead,
            "reported":rows.len(),"paired_heights":paired_count,"observed_alive_model_absent":observed_alive_model_absent,
            "observed_dead_model_present":observed_dead_model_present,"height_scores_m":scores,"rows":rows}));
    }
    Ok(
        json!({"protocol":"tagged-height-recensus","scenario_sha256":run.input_hash(),
        "manifest_sha256":run.manifest_hash()?,"saved_cursor_utc_s":cursor,"origin_utc_s":start,
        "initial_tag_count":initial_count,"transplant_tag_count":registry.len()-initial_count,"followup_source":source,"followup_csv_sha256":checksum(csv),
        "scoring_sha256":checksum(include_bytes!("recensus.rs")),"metrics_sha256":checksum(include_bytes!("leaf_evaluation.rs")),
        "support":"All-model height scores use every reported living stem with a measured follow-up height and a living counterpart. Paired model and persistence scores additionally require a measured opening or planting height. Errors are prediction minus observation.",
        "dbh_support":"Observed follow-up minus opening on living field stems with DBH at the same recorded measurement height. Basal areas are subtotals in square metres over those stems.",
        "presence_support":"Living registered individuals at this visit. Unknown or omitted tags can be alive or dead. Bounds use only this visit and are counts, without a probability model.",
        "censuses":censuses}),
    )
}

pub(super) fn print(archive: &str, csv: &[u8], source: &str) -> Result<()> {
    let report = compare(Run::load(Path::new(archive))?, csv, source)?;
    println!("{}", crate::report_json(&report)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecosim::living::{Action, Event};

    fn study() -> Result<Run> {
        let mut scene: Value =
            serde_json::from_slice(include_bytes!("../../../data/layered.json"))?;
        scene["initial_inventories"]=json!(["west","east"].iter().enumerate().map(|(i,source)| {
            let p=&scene["plants"][i];
            json!({"source":source,"observation_period":"synthetic start","projection_sha256":"a".repeat(64),
                "base_scenario_sha256":"b".repeat(64),"stems":[{"plant_id":p["id"],"stock_id":p["id"],
                "tag":"01","taxon":"example","height_m":if i==0{p["height_m"].clone()}else{Value::Null},"dbh_cm":12}]})
        }).collect::<Vec<_>>());
        let mut r = Run::from_json(&serde_json::to_vec(&scene)?)?;
        r.seek(r.garden().end_exclusive())?;
        Ok(r)
    }

    fn evaluate(r: Run, rows: &str) -> Result<Value> {
        compare(
            r,
            format!("{}\n{rows}", HEADER.join(",")).as_bytes(),
            "test field sheet",
        )
    }

    #[test]
    fn dbh_subtotals_follow_matched_living_field_stems_at_the_same_height() -> Result<()> {
        let rows = b"plant_id,stock_id,tag,taxon,east_m,north_m,height_m,dbh_cm,dbh_height_m\n1,1,a,example,,,,20,1.30\n2,2,b,example,,,,30,1.37\n";
        let bytes = crate::inventory::derive(
            include_bytes!("../../../data/layered.json"),
            rows,
            "plot",
            "synthetic",
        )?;
        let mut run = Run::from_json(&bytes)?;
        let at = run.garden().end_exclusive();
        run.schedule(Event {
            at,
            sequence: run.next_sequence()?,
            action: Action::Remove { plant: PlantId(1) },
        })?;
        run.seek(at)?;
        let visit = |a: &str, b: &str| {
            compare(
                run.clone(),
                format!(
                    "{},dbh_cm,dbh_height_m\n{},plot,a,{a}\n{},plot,b,{b}",
                    HEADER.join(","),
                    at.0,
                    at.0
                )
                .as_bytes(),
                "synthetic follow-up",
            )
        };
        let report = visit("alive,,18,1.3", "alive,,33,1.37")?;
        let census = &report["censuses"][0];
        assert_eq!(census["state_sha256"], run.state().hash()?);
        assert_eq!(census["paired_living_dbhs"], 2);
        assert_eq!(census["paired_heights"], 0);
        assert_eq!(census["rows"][0]["model_present"], false);
        assert_eq!(census["rows"][0]["dbh"]["change_cm"], -2.);
        let areas = &census["paired_basal_area"];
        let expected = std::f64::consts::PI / 40000.;
        for (key, sum) in [
            ("opening_m2", 1300.),
            ("followup_m2", 1413.),
            ("change_m2", 113.),
        ] {
            assert!((areas[key].as_f64().unwrap() - expected * sum).abs() < 1e-14);
        }
        for (b, why) in [
            ("alive,,33,1.3", "different_measurement_heights"),
            ("alive,,33,", "unknown_measurement_height"),
            ("unobserved,,,", "unobserved"),
            ("alive,,,", "missing_followup_dbh"),
        ] {
            let other = visit("dead,,18,1.3", b)?;
            let v = &other["censuses"][0];
            assert_eq!(v["paired_living_dbhs"], 0);
            assert!(v["paired_basal_area"].is_null());
            assert_eq!(v["rows"][1]["dbh"]["exclusion"], why);
            assert_eq!(v["state_sha256"], census["state_sha256"]);
        }
        for invalid in [
            "alive,,NaN,1.3",
            "alive,,0,1.3",
            "alive,,18,inf",
            "alive,,,1.3",
            "unobserved,,18,1.3",
        ] {
            assert!(visit(invalid, "alive,,,").is_err());
        }
        Ok(())
    }

    #[test]
    fn followup_diameters_are_external_observations_with_their_measurement_point() -> Result<()> {
        let run = study()?;
        let at = run.state().at.0;
        let with = |rows: &str| {
            compare(
                run.clone(),
                format!(
                    "{},stem_diameter_cm,diameter_point\n{rows}",
                    HEADER.join(",")
                )
                .as_bytes(),
                "visit",
            )
        };
        let obs = with(&format!("{at},west,01,alive,,4.2,unspecified"))?;
        let census = &obs["censuses"][0];
        assert_eq!(census["state_sha256"], run.state().hash()?);
        assert_eq!(
            census["rows"][0]["observed_stem_diameter"],
            json!({"cm":4.2,"measurement_point":"unspecified"})
        );
        assert_eq!(census["paired_heights"], 0);
        assert!(with(&format!("{at},west,01,unobserved,,4.2,unspecified")).is_err());
        Ok(())
    }

    #[test]
    fn scoring_uses_exact_branch_and_shared_support_at_each_visit() -> Result<()> {
        let base = study()?;
        let start = base.garden().start();
        let mut cut = base.fork(start)?;
        let early = start.0 + base.step_seconds();
        let end = base.garden().end_exclusive();
        cut.schedule(Event {
            at: Tick(early),
            sequence: cut.next_sequence()?,
            action: Action::Remove { plant: PlantId(1) },
        })?;
        cut.seek(end)?;
        let rows = format!(
            "{},west,01,alive,1.6\n{early},west,01,dead,\n{},east,01,alive,1.2",
            end.0, end.0
        );
        let original = evaluate(base, &rows)?;
        let revised = evaluate(cut, &rows)?;
        assert_ne!(original["manifest_sha256"], revised["manifest_sha256"]);
        let v = &original["censuses"][0];
        assert_eq!(v["at_utc_s"], early);
        assert_eq!(v["not_reported"], 1);
        assert_eq!(v["observed_dead_model_present"], 1);
        assert_eq!(
            v["tagged_presence"],
            json!({"modeled":2,"field_min":0,"field_max":1,
            "model_minus_field_min":1,"model_minus_field_max":2})
        );
        assert!(v["height_scores_m"].is_null());
        let last = &original["censuses"][1];
        assert_eq!(last["paired_heights"], 1);
        assert_eq!(last["rows"][0]["plant_id"], 1);
        let basis = &last["rows"][0]["height_basis"];
        assert_eq!(basis["pool"], "structural");
        let height = basis["reference_height_m"].as_f64().unwrap()
            * (basis["current_mol_c"].as_f64().unwrap()
                / basis["reference_mol_c"].as_f64().unwrap())
            .cbrt();
        assert_eq!(Some(height), last["rows"][0]["predicted_height_m"].as_f64());
        assert!(revised["censuses"][1]["rows"][0]["height_basis"].is_null());
        assert_eq!(
            last["rows"][1]["height_exclusion"],
            "missing_measured_initial_height"
        );
        assert_eq!(last["height_scores_m"]["persistence"]["under"], 1);
        assert_eq!(last["height_scores_m"]["model"]["n"], 1);
        assert_eq!(revised["censuses"][1]["observed_alive_model_absent"], 1);
        assert_eq!(
            revised["censuses"][1]["tagged_presence"]["model_minus_field_max"],
            -1
        );
        assert!(revised["censuses"][1]["height_scores_m"].is_null());
        Ok(())
    }

    #[test]
    fn transplant_followup_uses_the_entry_date_and_only_measured_planting_heights() -> Result<()> {
        let mut run = Run::from_json(include_bytes!("../../../data/bare-garden.json"))?;
        let plan = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/experiments/tagged-planting.json");
        let events = run.read_plan(&plan)?;
        let (first, second) = (events[0].at, events[1].at);
        let start = run.garden().start();
        run.schedule_many(events)?;
        let end = run.garden().end_exclusive();
        run.seek(end)?;
        let fixture = include_bytes!("../../../data/experiments/tagged-followup.csv");
        let report = compare(run.clone(), fixture, "Synthetic follow-up")?;
        assert_eq!(report["transplant_tag_count"], 2);
        assert_eq!(report["initial_tag_count"], 0);
        let a = &report["censuses"][0];
        assert_eq!(a["eligible_tag_count"], 1);
        assert_eq!(a["not_reported"], 0);
        assert_eq!(a["rows"][0]["transplanted_at_utc_s"], first.0);
        assert_eq!(a["rows"][0]["recorded_taxon"], "Synthetic street tree");
        assert_eq!(a["rows"][0]["measured_initial_height_m"], 1.25);
        assert_eq!(a["height_scores_m"]["persistence"]["exact"], 1);
        let b = &report["censuses"][1];
        assert_eq!(b["field_alive"], 0);
        assert_eq!(b["field_dead"], 0);
        assert_eq!(b["field_unobserved"], 1);
        assert_eq!(b["not_reported"], 1);
        assert_eq!(a["tagged_presence"]["modeled"], 1);
        assert_eq!(
            b["tagged_presence"],
            json!({"modeled":2,"field_min":0,"field_max":2,
            "model_minus_field_min":0,"model_minus_field_max":2})
        );
        assert!(b["all_model_height_scores_m"].is_null());
        let closing = &report["censuses"][2];
        assert_eq!(closing["all_model_height_scores_m"]["n"], 2);
        assert_eq!(closing["height_scores_m"]["model"]["n"], 1);
        let row = &closing["rows"][1];
        assert!(row["measured_initial_height_m"].is_null());
        assert!(row["signed_error_m"].is_null());
        assert_eq!(
            row["model_error_m"].as_f64().unwrap(),
            row["predicted_height_m"].as_f64().unwrap() - 1.31
        );
        let obs =
            |at: Tick, tag: &str| format!("{},Synthetic planting sheet,{tag},alive,1.4", at.0);
        assert!(evaluate(run.clone(), &obs(first, "001")).is_err());
        assert!(evaluate(run.clone(), &obs(first, "002")).is_err());
        let missing = evaluate(run.clone(), &obs(end, "002"))?;
        assert_eq!(missing["censuses"][0]["not_reported"], 1);
        assert_eq!(
            missing["censuses"][0]["rows"][0]["height_exclusion"],
            "missing_measured_initial_height"
        );
        run.seek(first)?;
        assert!(evaluate(run.clone(), &obs(second, "002")).is_err());
        let earlier = run.fork(start)?;
        assert!(compare(earlier, fixture, "Future visits").is_err());
        Ok(())
    }

    #[test]
    fn observations_never_modify_forecast_or_baseline() -> Result<()> {
        let run = study()?;
        let end = run.state().at.0;
        let a = evaluate(
            run.clone(),
            &format!("{end},west,01,alive,0.8\n{end},east,01,unobserved,"),
        )?;
        let b = evaluate(run, &format!("{end},east,01,alive,\n{end},west,01,alive,9"))?;
        assert_eq!(a["manifest_sha256"], b["manifest_sha256"]);
        assert_ne!(a["followup_csv_sha256"], b["followup_csv_sha256"]);
        let (a, b) = (&a["censuses"][0], &b["censuses"][0]);
        assert_eq!(a["state_sha256"], b["state_sha256"]);
        for k in ["predicted_height_m", "measured_initial_height_m"] {
            assert_eq!(a["rows"][0][k], b["rows"][0][k]);
        }
        assert_eq!(a["rows"][1]["height_exclusion"], "unobserved");
        assert_eq!(b["rows"][1]["height_exclusion"], "missing_followup_height");
        assert_ne!(a["height_scores_m"], b["height_scores_m"]);
        Ok(())
    }

    #[test]
    fn rejects_ambiguous_tags_invalid_status_and_unarchived_times() -> Result<()> {
        let mut run = study()?;
        let start = run.garden().start().0;
        let at = start + run.step_seconds();
        run.seek(Tick(at))?;
        for rows in [
            String::new(),
            format!("{at},south,01,alive,1"),
            format!("{at},west,1,alive,1"),
            format!("{at},west,01,alive,1\n{at},west,01,dead,"),
            format!("{start},west,01,alive,1"),
            format!("{},west,01,alive,1", at - 1),
            format!("{},west,01,alive,1", at + run.step_seconds()),
            format!("{at},west,01,dead,1"),
            format!("{at},west,01,alive,NaN"),
            format!("{at},west,01,alive,0"),
            format!("{at},west,01,unknown,"),
        ] {
            assert!(evaluate(run.clone(), &rows).is_err(), "{rows}");
        }
        Ok(())
    }
}

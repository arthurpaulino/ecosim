//! Compare the configured mixed stores against a matched all-fine run.
use ecosim::{Metres, Tick, living::Run};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn evaluate(run: &mut Run) -> Result<Value> {
    let mut ticks: BTreeSet<_> = run.events().iter().map(|e| e.at.0).collect();
    ticks.insert(run.garden().end_exclusive().0);
    let mut transfers = vec![];
    let clock = Instant::now();
    for t in ticks {
        let s = run.seek(Tick(t))?;
        if let Some(n) = &s.nitrogen
            && !n.boundary_transfers.is_empty()
        {
            transfers.push(json!({"at":t,"actual_transfers":n.boundary_transfers}));
        }
    }
    let elapsed = clock.elapsed().as_secs_f64();
    let s = run.state();
    let n = s
        .nitrogen
        .as_ref()
        .ok_or("scenario ended without tracked nitrogen")?;
    Ok(
        json!({"manifest_sha256":run.manifest_hash()?,"scenario_sha256":run.input_hash(),"state_sha256":s.hash()?,
        "integration_and_sampling_seconds":elapsed,"tracked_mg_n_by_plant":s.plants.iter().map(|p|(p.id.0,p.tracked_mg_n)).collect::<BTreeMap<_,_>>(),
        "nitrogen":n,"count_residual_mg_n":n.residual_mg_n(&s.plants),"carbon_residual_mol":s.budget.carbon_residual_mol_c,
        "transfers_at_event_boundaries":transfers}),
    )
}

pub(super) fn study(bytes: &[u8]) -> Result<()> {
    let mut mixed = Run::from_json(bytes)?;
    let tiles = mixed
        .nitrogen_tiles()
        .ok_or("scenario requires a nitrogen_tiles layout")?;
    let grid = tiles.grid.clone();
    let layout = serde_json::to_value(tiles)?;
    let mut doc: Value = serde_json::from_slice(bytes)?;
    doc["nitrogen_tiles"]["coarse_tiles"] = json!([]);
    let mut fine = Run::from_json(&serde_json::to_vec(&doc)?)?;
    let control = evaluate(&mut fine)?;
    let candidate = evaluate(&mut mixed)?;
    let mut paired = BTreeMap::new();
    for (&cell, p) in &fine.state().nitrogen.as_ref().unwrap().surface {
        let pos = |index| Metres((f64::from(index) + 0.5) * grid.width_m.0);
        let id = mixed.nitrogen_surface_id(pos(cell % grid.columns), pos(cell / grid.columns))?;
        let row = paired.entry(id).or_insert([0_i64; 2]);
        row[0] += (p.mineral_mg_n + p.residue_mg_n) as i64;
    }
    for (&id, p) in &mixed.state().nitrogen.as_ref().unwrap().surface {
        paired.entry(id).or_insert([0; 2])[1] = (p.mineral_mg_n + p.residue_mg_n) as i64;
    }
    let surface:Vec<_>=paired.iter().map(|(key,[f,m])|json!({"tile_id":key,"fine_sum_mg_n":f,"mixed_mg_n":m,"difference_mg_n":m-f})).collect();
    println!(
        "{}",
        crate::report_json(
            &json!({"format":"nutrient-resolution","status":"experimental numerical comparison",
        "comparison":"Identical native faces, management and landscape. The control resolves every native nutrient cell. Compare extensive fine stocks summed to the configured tiles.",
        "layout":layout,"model_sha256":mixed.component_hashes(),"report_sha256":ecosim::checksum(include_bytes!("nutrient_resolution.rs")),
        "fine":control,"mixed":candidate,"ending_surface":surface,"process_peak_rss_kib":crate::process_peak_rss_kib()})
        )?
    );
    Ok(())
}

pub(super) fn field(bytes: &[u8], at: Tick) -> Result<()> {
    let mut run = Run::from_json(bytes)?;
    run.seek(at)?;
    let grid = run.garden().grid();
    println!(
        "{}",
        crate::report_json(&json!({
            "format":"surface-nitrogen-field",
            "status":"experimental surface mineral and residue N, uniformly distributed within each source store",
            "at":run.state().at,"scenario_sha256":run.input_hash(),"manifest_sha256":run.manifest_hash()?,
            "state_sha256":run.state().hash()?,"grid":grid,"nitrogen_tiles":run.nitrogen_tiles(),
            "field":run.surface_nitrogen_on(grid)?
        }))?
    );
    Ok(())
}

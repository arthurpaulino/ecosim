//! Transfer a first-perch kernel to a distinct source-tree isolation class.
use super::*;
use ecosim::{Tick, living::Run};
use serde::Deserialize;
const DATA: &[u8] = include_bytes!("../../../../data/observations/bird-first-perch.json");
#[derive(Deserialize)]
struct Origin {
    origin: String,
    flights: u32,
    hundredths: [u32; 4],
}
impl Origin {
    fn shares(&self) -> Result<[f64; 4]> {
        let sum = self.hundredths.iter().map(|&v| u64::from(v)).sum::<u64>();
        if self.flights == 0 || sum == 0 || self.hundredths.iter().any(|v| *v > 100) {
            return Err("invalid flight table row".into());
        }
        Ok(self.hundredths.map(|v| f64::from(v) / sum as f64))
    }
}
#[derive(Deserialize)]
struct Table {
    source: String,
    table: String,
    destinations: [String; 4],
    origins: [Origin; 4],
}
fn example(table: &Table) -> Result<Value> {
    let mut scene: Value = serde_json::from_slice(ecosim::living::DEMO)?;
    let garden = &mut scene["environment"];
    garden["grid"] = json!({"columns":4,"rows":1,"width_m":1});
    garden["wall"] = Value::Null;
    garden["capacity_m"] = json!(vec![0.1; 4]);
    garden["initial_water_m"] = json!(vec![0.; 4]);
    let forcing = garden["forcing"]
        .as_array_mut()
        .ok_or("missing fixture intervals")?;
    forcing.truncate(1);
    let start = forcing[0]["start"]
        .as_i64()
        .ok_or("missing fixture start")?;
    forcing[0]["end"] = json!(start + 900);
    scene["step_seconds"] = json!(900);
    scene["events"] = json!([]);
    scene["plants"] = json!([]);
    let mut patches = vec![];
    let mut rows = vec![];
    for (idx, label) in table.destinations.iter().enumerate() {
        patches.push(
            json!({"id":idx,"habitat":label,"west_m":idx,"east_m":idx+1,"south_m":0,"north_m":1}),
        );
        let routes = if idx == 2 {
            table.origins[2]
                .hundredths
                .iter()
                .enumerate()
                .filter(|(_, n)| **n > 0)
                .map(|(i, w)| json!({"destination":{"patch":i},"weight":w}))
                .collect()
        } else {
            vec![json!({"destination":{"patch":idx},"weight":1})]
        };
        rows.push(json!({"patch":idx,"initial":if idx==2{table.origins[3].flights}else{0},"routes":routes}));
    }
    scene["habitat_movement"] = json!({"model":ecosim::living::FAUNA_MODEL,"seed":0,"period_seconds":900,"patches":patches,
        "provenance":format!("{}; habitat classes occupy illustrative rectangles. One occasion represents one observed post-feeding flight.",table.source),
        "populations":[{"id":1,"taxon":"observed diurnal avian frugivores","rows":rows}],"immigration":[]});
    Ok(scene)
}
fn distance(p: [f64; 4], q: [f64; 4]) -> f64 {
    0.5 * p.iter().zip(q).map(|(a, b)| (a - b).abs()).sum::<f64>()
}
pub(crate) fn scenario() -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&example(&serde_json::from_slice(
        DATA,
    )?)?)?)
}
pub(crate) fn report() -> Result<Value> {
    let t: Table = serde_json::from_slice(DATA)?;
    if t.origins[2].origin != "isolated tree <20 m" || t.origins[3].origin != "isolated tree >70 m"
    {
        return Err("unexpected isolation rows".into());
    }
    let p = t.origins[2].shares()?;
    let q = t.origins[3].shares()?;
    let pooled_n: u32 = t.origins[..3].iter().map(|r| r.flights).sum();
    let mut pooled = [0.; 4];
    for r in &t.origins[..3] {
        for (a, v) in pooled.iter_mut().zip(r.shares()?) {
            *a += v * f64::from(r.flights) / f64::from(pooled_n);
        }
    }
    let mut run = Run::from_json(&serde_json::to_vec(&example(&t)?)?)?;
    let end = Tick(run.garden().start().0 + run.step_seconds());
    let state = run.seek(end)?;
    let population = &state.fauna[&1];
    let flights = t.origins[3].flights;
    if population.residual() != 0 || population.in_patch.values().sum::<u64>() != u64::from(flights)
    {
        return Err("first-perch flight budget".into());
    }
    for (index, share) in p.iter().enumerate() {
        if (population.in_patch[&(index as u32)] as f64 - share * f64::from(flights)).abs() >= 1. {
            return Err("systematic allocation differs from an expected destination count by one flight or more".into());
        }
    }
    let realization = json!({"counts":population.in_patch,"state_sha256":state.hash()?,"manifest_sha256":run.manifest_hash()?});
    Ok(
        json!({"protocol":"first-perch-isolation-transfer","status":"experimental within-study transfer","observation":t.table,"source":t.source,
        "source_origin":t.origins[2].origin,"test_origin":t.origins[3].origin,"source_flights":t.origins[2].flights,"test_flights":t.origins[3].flights,
        "destinations":t.destinations,"near_kernel":p,"observed_far":q,"signed_errors":std::array::from_fn::<_,4,_>(|i|p[i]-q[i]),
        "pooled_training_kernel":pooled,"total_variation":{"near_kernel":distance(p,q),"uniform":distance([0.25;4],q),"stay_in_origin_class":distance([0.,0.,1.,0.],q),"pooled_training":distance(pooled,q)},
        "simulation":{"replicates":1,"first":realization,"check":"Every printed destination is within one flight of its prescribed expectation. Field scores use expected shares."},
        "interpretation":"First observed perch following feeding. Population abundance, seed retention and deposition require separate observations.",
        "data_sha256":ecosim::checksum(DATA),"scorer_sha256":ecosim::checksum(include_bytes!("bird_flights.rs")),"process_sha256":ecosim::checksum(include_bytes!("../../../engine/src/community/fauna.rs"))}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn target_only_supplies_exposure_and_observations() -> Result<()> {
        let mut table: Table = serde_json::from_slice(DATA)?;
        let original = example(&table)?;
        table.origins[3].hundredths = [0, 0, 0, 100];
        assert_eq!(example(&table)?, original);
        assert_eq!(distance([1., 0., 0., 0.], [0., 1., 0., 0.]), 1.);
        Ok(())
    }
}

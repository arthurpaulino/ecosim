use super::*;

struct ReliabilityBundle {
    comparisons: Vec<Value>,
    soil: Value,
    growth: Value,
    trema_transfer: Value,
    leaf: Value,
    grass: Value,
    pollination: Value,
    litter: Value,
    survival: Value,
    crowns: Value,
    fair_hill: Value,
    woody: Value,
    roof: Value,
    harvest: Value,
    partition: Value,
    pearson: Value,
    trumbull: Value,
    orchard: Value,
    chamber_water: Value,
}

fn collect_bundle(
    fits: &drydown::transfer::forward::summer::Training,
) -> Result<ReliabilityBundle> {
    let soil = drydown::transfer::regional(fits)?;
    let growth = crate::site_growth::structure::report()?;
    let trema_transfer = crate::site_growth::transfer::report(&growth)?;
    let leaf = light::chamber_transfer()?;
    let grass = grass::engine_report()?;
    let pollination = super::pollination::report()?;
    let litter = super::litter::report()?;
    let mut comparisons = vec![
        pollination["comparison"].clone(),
        litter["comparison"].clone(),
    ];
    let survival = survival::report()?;
    comparisons.extend(
        survival["comparisons"]
            .as_array()
            .ok_or("missing survival comparisons")?
            .iter()
            .cloned(),
    );
    for row in soil["stations"]
        .as_array()
        .ok_or("regional stations missing")?
    {
        let scores = &row["evaluation"]["scores"];
        comparisons.push(json!({"target":row["station"],"units":"m³/m³","support":"one station, daily surface moisture",
            "model":scores["drydown"], "baselines":{"fixed_initial":scores["fixed_initial"],"rain_only":scores["rain_only"]},
            "updated_baseline":scores["previous_day"],"status":row["evaluation"]["status"]}));
    }
    for arm in growth["arms"]
        .as_array()
        .ok_or("structure comparison missing")?
    {
        for (name, units) in [("height_m", "m"), ("collar_cm", "cm"), ("crown_m2", "m²")] {
            let s = &arm["scores"][name];
            comparisons.push(json!({"target":format!("{} {name}",arm["arm"].as_str().ok_or("missing treatment")?),
                "units":units,"support":"two previously examined pooled census means at one site",
                "model":s["model"], "baselines":{"persistence":s["persistence"],"prior_trend":s["prior_trend"]}}));
        }
    }
    let crowns = crown::report()?;
    comparisons.extend(
        crowns["comparisons"]
            .as_array()
            .ok_or("missing canopy comparisons")?
            .iter()
            .cloned(),
    );
    let fair_hill = super::fair_hill::report()?;
    comparisons.extend(
        fair_hill["comparisons"]
            .as_array()
            .ok_or("missing Fair Hill comparisons")?
            .iter()
            .cloned(),
    );
    comparisons.push(trema_transfer["comparison"].clone());
    comparisons.push(trema_transfer["poco_das_antas"]["comparison"].clone());
    let held = &leaf["acquisition_holdout"];
    comparisons.push(json!({"target":"leaf light response","units":"µmol CO₂ m⁻² s⁻¹","support":"one reserved low-light acquisition; plant identity unverified",
        "model":held["fitted_metrics"],"baselines":{"constant":held["constant_metrics"],"frozen_curve":held["frozen_metrics"]}}));
    comparisons.extend(
        grass["comparisons"]
            .as_array()
            .ok_or("missing grass comparisons")?
            .iter()
            .cloned(),
    );
    let woody = woody::report()?;
    comparisons.extend(
        woody["comparisons"]
            .as_array()
            .ok_or("missing woody comparisons")?
            .iter()
            .cloned(),
    );
    let roof = roof::report()?;
    comparisons.push(roof["comparison"].clone());
    let harvest = biomass::report()?;
    comparisons.push(harvest["comparison"].clone());
    let partition = harvest_partition::report()?;
    for site in ["curvelo", "federal_district"] {
        comparisons.push(partition[site]["comparison"].clone());
    }
    let pearson = super::pearson::report()?;
    comparisons.push(pearson["comparison"].clone());
    let trumbull = super::pearson::transfer()?;
    comparisons.push(trumbull["comparison"].clone());
    let orchard = orchard_light::report()?;
    comparisons.extend(
        orchard["comparisons"]
            .as_array()
            .ok_or("missing orchard light comparisons")?
            .iter()
            .cloned(),
    );
    let chamber_water = chamber_water::report(&leaf)?;
    comparisons.push(chamber_water["comparison"].clone());
    comparisons.extend(
        pollination["south_florida"]["comparisons"]
            .as_array()
            .ok_or("missing paired flower comparisons")?
            .iter()
            .cloned(),
    );
    Ok(ReliabilityBundle {
        comparisons,
        soil,
        growth,
        trema_transfer,
        leaf,
        grass,
        pollination,
        litter,
        survival,
        crowns,
        fair_hill,
        woody,
        roof,
        harvest,
        partition,
        pearson,
        trumbull,
        orchard,
        chamber_water,
    })
}

pub(crate) fn collect_comparisons() -> Result<Vec<Value>> {
    let fits = drydown::transfer::forward::summer::frozen()?;
    Ok(collect_bundle(&fits)?.comparisons)
}

/// Keep signed errors on their native units and observational supports.
pub(crate) fn print(as_json: bool) -> Result<()> {
    use drydown::transfer::forward::summer;
    let fits = summer::frozen()?;
    let ReliabilityBundle {
        comparisons,
        soil,
        growth,
        trema_transfer,
        leaf,
        grass,
        pollination,
        litter,
        survival,
        crowns,
        fair_hill,
        woody,
        roof,
        harvest,
        partition,
        pearson,
        trumbull,
        orchard,
        chamber_water,
    } = collect_bundle(&fits)?;
    let forward = drydown::transfer::forward::report(&fits)?;
    let wetting = drydown::transfer::forward::wetting::report(&fits)?;
    let summer = summer::with_fits(&fits)?;
    let living_water = summer::july::with_fits(None, &fits)?;
    let seasons = summer::july::seasonal::with_fits(&fits)?;
    let birds = bird_flights::report()?;
    if as_json {
        println!(
            "{}",
            crate::report_json(&json!({"protocol":"engine-reliability",
            "chamber_water":chamber_water,"orchard_interception":orchard,"harvest_biomass":harvest,"stem_carbon_partition":partition,"pearson_old_pine_survival":pearson,"trumbull_old_pine_transfer":trumbull,"interpretation":"Signed error is prediction minus observation. Counts are descriptive. Separate supports and traits. No general validation grade or fitted bias correction.",
            "conventional_roof_discharge":roof,"conditional_canopy_transmission":crowns,"fair_hill_light":fair_hill,"bird_first_perch":birds,"comparisons":comparisons,"survival":survival,"trema_transfer":trema_transfer,"litter":litter,"pollination":pollination,"woody_leaf":woody,"soil_forward_2024":forward,"soil_forward_2025":wetting,"living_water_july":living_water,"living_water_aug_oct":seasons,"soil_forward_2026":summer,"soil":soil,"growth":growth,"leaf":leaf,"grass":grass,
            "uscrn_fitted_parameters_sha256":ecosim::checksum(summer::FROZEN),"scoring_sha256":ecosim::checksum(include_bytes!("../leaf_evaluation.rs")),
            "report_sha256":ecosim::checksum(include_bytes!("reliability.rs"))}))?
        );
        return Ok(());
    }
    println!("Computed water diagnostics and scores. Stated observation dates and inputs.");
    println!(
        "Field comparisons. N counts scored observations within the stated sampling support.\n"
    );
    println!(
        "{:<40} {:>4} {:>5} {:>5} {:>5} {:>9} {:>9} {:>9}  Units",
        "Outcome", "N", "High", "Low", "Equal", "Bias", "RMSE", "Best base"
    );
    let mut previous_support = "";
    for row in &comparisons {
        let support = row["support"]
            .as_str()
            .ok_or("missing observational support")?;
        if support != previous_support {
            println!("\n{support}");
            previous_support = support;
        }
        let label = row["target"].as_str().ok_or("missing outcome")?;
        let s = &row["model"];
        if s.is_null() {
            println!(
                "{label:<40}  {}",
                row["status"].as_str().unwrap_or("unscored")
            );
            continue;
        }
        let baselines = row["baselines"].as_object().ok_or("missing baselines")?;
        let best = if baselines.is_empty() {
            "—".to_owned()
        } else {
            format!(
                "{:.4}",
                baselines
                    .values()
                    .filter_map(|b| b["rmse"].as_f64())
                    .reduce(f64::min)
                    .ok_or("missing baseline RMSE")?
            )
        };
        println!(
            "{label:<40} {:>4} {:>5} {:>5} {:>5} {:>+9.4} {:>9.4} {best:>9}  {}",
            s["n"].as_u64().ok_or("missing count")?,
            s["over"].as_u64().ok_or("missing count")?,
            s["under"].as_u64().ok_or("missing count")?,
            s["exact"].as_u64().ok_or("missing count")?,
            s["bias"].as_f64().ok_or("missing bias")?,
            s["rmse"].as_f64().ok_or("missing RMSE")?,
            row["units"].as_str().ok_or("missing unit")?
        );
    }
    let tv = &birds["total_variation"];
    println!(
        "\nFirst-perch flight transfer, {} flights from far isolated trees. Total variation {:.3} for the near-tree kernel, {:.3} for uniform destinations.",
        birds["test_flights"],
        tv["near_kernel"].as_f64().ok_or("missing flight score")?,
        tv["uniform"].as_f64().ok_or("missing flight control")?
    );
    let signs = &soil["new_station_signs"];
    println!(
        "\nMean soil error at newly reserved stations: {} positive, {} negative, {} zero ({} scored).",
        signs["positive_bias"], signs["negative_bias"], signs["zero_bias"], signs["scored"]
    );
    println!("\nJune 2024 forward test, drydown RMSE in m³/m³");
    println!(
        "{:<27} {:>11} {:>11} {:>11} {:>11} {:>11}",
        "Station", "Transfer", "Local cap.", "Local both", "Local bias", "Fixed start"
    );
    for row in forward["stations"]
        .as_array()
        .ok_or("missing forward stations")?
    {
        let name = row["station"].as_str().ok_or("missing station")?;
        let arms = &row["arms"];
        let get = |arm: &str, model: &str, measure: &str| {
            arms[arm]["scores"][model][measure]
                .as_f64()
                .map_or_else(|| "—".into(), |v| format!("{v:.4}"))
        };
        println!(
            "{name:<27} {:>11} {:>11} {:>11} {:>11} {:>11}",
            get("transferred", "drydown", "rmse"),
            get("local_capacity", "drydown", "rmse"),
            get("local_capacity_and_recession", "drydown", "rmse"),
            get("local_capacity_and_recession", "drydown", "bias"),
            get("transferred", "fixed_initial", "rmse")
        );
    }
    let local = &forward["signs_by_arm"]["local_capacity_and_recession"];
    println!(
        "Locally calibrated mean errors: {} high, {} low, {} exact across {} scored stations.",
        local["station_mean_high"],
        local["station_mean_low"],
        local["station_mean_exact"],
        local["scored"]
    );
    println!("\nJune 2025 forward test of locally fitted effective rain (m³/m³)");
    println!(
        "{:<27} {:>8} {:>10} {:>10} {:>10} {:>10}",
        "Station", "Fraction", "Full RMSE", "Fit RMSE", "Fit bias", "Fixed RMSE"
    );
    for station in wetting["stations"]
        .as_array()
        .ok_or("missing wetting stations")?
    {
        let name = station["station"].as_str().ok_or("station name")?;
        let fit = &station["effective_rain"]["scores"];
        if let Some(bias) = fit["drydown"]["bias"].as_f64() {
            let rmse = fit["drydown"]["rmse"].as_f64().ok_or("missing fit RMSE")?;
            let fixed = fit["fixed_initial"]["rmse"]
                .as_f64()
                .ok_or("missing fixed start")?;
            println!(
                "{name:<27} {:>8.2} {:>10.4} {rmse:>10.4} {bias:>+10.4} {fixed:>10.4}",
                station["rain_fraction"]
                    .as_f64()
                    .ok_or("missing fraction")?,
                station["full_rain"]["scores"]["drydown"]["rmse"]
                    .as_f64()
                    .ok_or("missing control")?
            );
        } else {
            println!(
                "{name:<27} {}",
                if station["evaluation_projection_acquired"] == false {
                    "projection unavailable"
                } else {
                    "insufficient coverage"
                }
            );
        }
    }
    let summary = &wetting["summary"];
    println!(
        "Mean errors {} high, {} low, {} exact. Beat both fixed-origin baselines at {} stations.",
        summary["mean_high"],
        summary["mean_low"],
        summary["mean_exact"],
        summary["beats_both_fixed_origin"]
    );
    println!("\nJune 2026 holdout, soil moisture in m³/m³");
    println!(
        "{:<27} {:>11} {:>11} {:>11} {:>11} {:>11}",
        "Station", "Spring RMSE", "Summer RMSE", "Demand RMSE", "Demand bias", "High/low"
    );
    for row in summer["stations"]
        .as_array()
        .ok_or("missing summer station roster")?
    {
        let get = |arm: &str, metric: &str| {
            row["arms"][arm]["scores"]["drydown"][metric]
                .as_f64()
                .map_or_else(|| "—".into(), |v| format!("{v:.4}"))
        };
        let counts = &row["arms"]["summer_demand"]["scores"]["drydown"];
        let signs = counts["over"]
            .as_u64()
            .zip(counts["under"].as_u64())
            .map_or_else(|| "—".into(), |(high, low)| format!("{high}/{low}"));
        println!(
            "{:<27} {:>11} {:>11} {:>11} {:>11} {:>11}",
            row["station"].as_str().ok_or("missing station")?,
            get("spring", "rmse"),
            get("summer_constant", "rmse"),
            get("summer_demand", "rmse"),
            get("summer_demand", "bias"),
            signs
        );
    }
    let signs = &summer["summary"]["summer_demand"];
    println!(
        "Demand-scaled mean errors {} high, {} low, {} exact. Beat both fixed-origin baselines at {} of {} scored stations.",
        signs["mean_high"],
        signs["mean_low"],
        signs["mean_exact"],
        signs["beats_both_fixed_origin"],
        signs["scored"]
    );
    println!(
        "\nJuly 2026 living surface-water forecast, station mean high/low/equal {}, stations beating both fixed-origin controls {}.",
        living_water["site_mean_high_low_equal"], living_water["beats_both_fixed_origin"]
    );
    for (label, key) in [
        ("complete calendar months", "full_month_sites"),
        ("weather-gap restarts", "all_segment_sites"),
    ] {
        let s = &seasons[key];
        println!(
            "August–October 2026 {label}, {} wet and {} dry station means. Lower RMSE than both controls at {} of {} stations.",
            s["mean_high"], s["mean_low"], s["beats_both"], s["scored"]
        );
    }
    println!(
        "Best base is the lowest RMSE among the listed fixed-input comparators for that row. Use --json for each baseline, previous-day updates, dates, sources and exclusions."
    );
    Ok(())
}

#![forbid(unsafe_code)]

mod carbon_inventory;
mod community_grid;
mod ensemble;
mod experiments;
mod forest_map;
mod forest_opening;
mod inventory;
mod landscape_clock;
mod landscape_replicates;
mod leaf_evaluation;
mod mcp;
mod nutrient_resolution;
mod planting;
mod recensus;
mod reference_inventory;
mod regional_landscape;
mod resolution;
mod scoreboard;
mod seasonal;
mod site_growth;
mod site_knowledge;
mod site_weather;
mod soil_survey;
mod species;
mod stand_resolution;
mod usage;
mod uscrn_hourly;
mod validate;
use std::{fs::File, io::Read};

/// High-water RSS of this process, including input parsing and previous draws/grids.
fn process_peak_rss_kib() -> Option<u64> {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|l| l.strip_prefix("VmHWM:"))?
                .split_ascii_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
}

/// The default applies to statistics with no quantity in their own field
/// name. Specific quantities (water, survival, growth, etc.) take precedence.
fn report_json(report: &(impl serde::Serialize + ?Sized)) -> serde_json::Result<String> {
    use ecosim::claim::ClaimClass::*;
    let default = match std::env::args().nth(1).as_deref() {
        Some(
            "fia-trees"
            | "fia-stands"
            | "shorea-growth"
            | "shorea-spatial"
            | "biomass-check"
            | "crown-check"
            | "woody-structure"
            | "trema-transfer"
            | "juvenile-check"
            | "growth-summary"
            | "fit-growth-pace"
            | "stem-partition-check"
            | "site-growth"
            | "stand-resolution",
        ) => Calibrated,
        Some(
            "fia-succession"
            | "fia-ingrowth"
            | "fia-disturbances"
            | "fia-stand-disturbances"
            | "community-census"
            | "species-library"
            | "survival-check"
            | "pollination-check"
            | "bird-flight-check"
            | "litter-check"
            | "pearson-survival"
            | "habitat-census",
        ) => Stated,
        _ => Computed,
    };
    serde_json::to_string_pretty(&ecosim::claim::labelled(report, default)?)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, rest @ ..] if cmd == "mcp" => mcp::run(rest),
        [cmd, file, rest @ ..] if cmd == "import-boundary" => {
            let (mut cell_m, mut lat, mut lon) = (10.0_f64, -23.5505_f64, -46.6333_f64);
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--cell-m" => {
                        let val = rest.get(i + 1).ok_or("missing value for --cell-m")?;
                        cell_m = val.parse()?;
                        i += 2;
                    }
                    "--lat" => {
                        let val = rest.get(i + 1).ok_or("missing value for --lat")?;
                        lat = val.parse()?;
                        i += 2;
                    }
                    "--lon" => {
                        let val = rest.get(i + 1).ok_or("missing value for --lon")?;
                        lon = val.parse()?;
                        i += 2;
                    }
                    other => return Err(format!("unknown import-boundary option `{other}`").into()),
                }
            }
            let boundary = ecosim::formats::import_boundary_path(
                std::path::Path::new(file),
                ecosim::geodesy::Wgs84Point {
                    latitude_deg: lat,
                    longitude_deg: lon,
                },
            )?;
            let mask = ecosim::formats::rasterize_boundary(&boundary, cell_m)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "boundary": boundary,
                    "rasterized": mask,
                }))?
            );
            Ok(())
        }
        [cmd, file, cols, rows, rest @ ..] if cmd == "import-dem" => {
            let (mut width_m, mut lat, mut lon) = (10.0_f64, -23.5505_f64, -46.6333_f64);
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--width-m" => {
                        let val = rest.get(i + 1).ok_or("missing value for --width-m")?;
                        width_m = val.parse()?;
                        i += 2;
                    }
                    "--lat" => {
                        let val = rest.get(i + 1).ok_or("missing value for --lat")?;
                        lat = val.parse()?;
                        i += 2;
                    }
                    "--lon" => {
                        let val = rest.get(i + 1).ok_or("missing value for --lon")?;
                        lon = val.parse()?;
                        i += 2;
                    }
                    other => return Err(format!("unknown import-dem option `{other}`").into()),
                }
            }
            let dem = ecosim::formats::import_elevation_path(
                std::path::Path::new(file),
                cols.parse()?,
                rows.parse()?,
                width_m,
                ecosim::geodesy::Wgs84Point {
                    latitude_deg: lat,
                    longitude_deg: lon,
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&dem)?);
            Ok(())
        }
        [cmd, file] if cmd == "import-weather" => {
            let weather = ecosim::formats::import_weather_path(std::path::Path::new(file))?;
            println!("{}", serde_json::to_string_pretty(&weather)?);
            Ok(())
        }
        [cmd, raster, crs, window, source] if cmd == "forest-map-window" => {
            use std::io::Write;
            let bytes = forest_map::extract(
                File::open(raster)?,
                &read_scenario(crs)?,
                &read_scenario(window)?,
                source,
            )?;
            Ok(std::io::stdout().lock().write_all(&bytes)?)
        }
        [cmd, site, flag, legend, regions]
            if cmd == "forest-opening-check" && flag == "--regions-only" =>
        {
            write_forest_report(forest_opening::regions_only(
                &read_scenario(site)?,
                &read_scenario(legend)?,
                &read_scenario(regions)?,
            )?)
        }
        [cmd, site, table, communities, legend, regions] if cmd == "forest-opening-check" => {
            write_forest_report(forest_opening::compare(
                &read_scenario(site)?,
                &read_scenario(table)?,
                &read_scenario(communities)?,
                &read_scenario(legend)?,
                &read_scenario(regions)?,
            )?)
        }
        [cmd, table, source] if cmd == "forest-inventory" => write_forest_report(
            reference_inventory::report(&read_scenario(table)?, source, None)?,
        ),
        [cmd, table, raster, table_source, map_source] if cmd == "forest-inventory" => {
            write_forest_report(reference_inventory::report(
                &read_scenario(table)?,
                table_source,
                Some((&read_scenario(raster)?, map_source)),
            )?)
        }
        [cmd, base, table, raster, crosswalk] if cmd == "import-forest-stock" => {
            use std::io::Write;
            Ok(std::io::stdout()
                .lock()
                .write_all(&reference_inventory::derive(
                    &read_scenario(base)?,
                    &read_scenario(table)?,
                    &read_scenario(raster)?,
                    &read_scenario(crosswalk)?,
                )?)?)
        }
        [cmd, base, legend, raster, source] if cmd == "import-ecoregions" => {
            use std::io::Write;
            let bytes = community_grid::ecoregions(
                &read_scenario(base)?,
                &read_scenario(legend)?,
                &read_scenario(raster)?,
                source,
            )?;
            Ok(std::io::stdout().lock().write_all(&bytes)?)
        }
        [cmd, base, legend, raster] if cmd == "import-community-grid" => community_grid::import(
            &read_scenario(base)?,
            &read_scenario(legend)?,
            &read_scenario(raster)?,
        ),
        [cmd, archive, start, end, bounds] if cmd == "planning-water-use" => {
            let rectangles: Vec<ecosim::living::PlotRect> =
                serde_json::from_slice(&read_scenario(bounds)?)?;
            let run = ecosim::living::Run::load(std::path::Path::new(archive))?;
            write_forest_report(run.planning_water_use(
                ecosim::Tick(start.parse()?),
                ecosim::Tick(end.parse()?),
                &rectangles,
                || false,
            )?)
        }
        [cmd, rest @ ..] if cmd == "landscape-clock" => landscape_clock::run(rest),
        [cmd, rest @ ..] if cmd == "regional-landscape" => regional_landscape::run(rest),
        [cmd, rest @ ..] if cmd == "landscape-replicates" => landscape_replicates::run(rest),
        [cmd, rest @ ..] if cmd == "scoreboard" => scoreboard::print(rest),
        [cmd, rest @ ..] if cmd == "validate" => validate::run(rest),
        [cmd, rest @ ..] if cmd == "shorea-growth" => {
            let held_out = match rest {
                [] => false,
                [flag] if flag == "--held-out" => true,
                _ => return Err("usage: nature shorea-growth [--held-out]".into()),
            };
            println!(
                "{}",
                crate::report_json(&experiments::shorea_growth::report(held_out)?)?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "shorea-spatial" => {
            let held_out = match rest {
                [] => false,
                [flag] if flag == "--held-out" => true,
                _ => return Err("usage: nature shorea-spatial [--held-out]".into()),
            };
            println!(
                "{}",
                crate::report_json(&experiments::shorea_spatial::report(held_out)?)?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "fia-succession" => {
            let held_out = match rest {
                [] => false,
                [flag] if flag == "--held-out" => true,
                _ => return Err("usage: nature fia-succession [--held-out]".into()),
            };
            println!(
                "{}",
                crate::report_json(&experiments::fia_succession::report(held_out)?)?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "fia-stands" => {
            let held_out = match rest {
                [] => false,
                [flag] if flag == "--held-out" => true,
                _ => return Err("usage: nature fia-stands [--held-out]".into()),
            };
            println!(
                "{}",
                crate::report_json(&experiments::fia_stands::report(held_out)?)?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "crown-position" => {
            let sensors = match rest {
                [] => false,
                [arg] if arg == "--sensors" => true,
                _ => return Err("usage: nature crown-position [--sensors]".into()),
            };
            println!(
                "{}",
                report_json(&planting::crown_position::report(sensors)?)?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "planting-report" => planting::print(rest),
        [cmd] if cmd == "seu-nico-geometry" => {
            println!(
                "{}",
                crate::report_json(&experiments::seu_nico_light::geometry::report()?)?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "seu-nico-light" => {
            let held_out = match rest {
                [] => false,
                [flag] if flag == "--held-out" => true,
                _ => return Err("usage: nature seu-nico-light [--held-out]".into()),
            };
            println!(
                "{}",
                crate::report_json(&experiments::seu_nico_light::report(held_out)?)?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "fia-ingrowth" => {
            let held_out = match rest {
                [] => false,
                [flag] if flag == "--held-out" => true,
                _ => return Err("usage: nature fia-ingrowth [--held-out]".into()),
            };
            println!(
                "{}",
                crate::report_json(&experiments::fia_ingrowth::report(held_out)?)?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "fia-disturbances" => {
            let held_out = match rest {
                [] => false,
                [flag] if flag == "--held-out" => true,
                _ => return Err("usage: nature fia-disturbances [--held-out]".into()),
            };
            println!(
                "{}",
                crate::report_json(&experiments::fia_disturbances::report(held_out)?)?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "fia-stand-disturbances" => {
            let held_out = match rest {
                [] => false,
                [flag] if flag == "--held-out" => true,
                _ => return Err("usage: nature fia-stand-disturbances [--held-out]".into()),
            };
            println!(
                "{}",
                crate::report_json(&experiments::fia_stand_disturbances::report(held_out)?)?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "fia-trees" => {
            let held_out = match rest {
                [] => false,
                [flag] if flag == "--held-out" => true,
                _ => return Err("usage: nature fia-trees [--held-out]".into()),
            };
            println!(
                "{}",
                crate::report_json(&experiments::fia_trees::report(held_out)?)?
            );
            Ok(())
        }
        [cmd] if cmd == "pue-season" => {
            println!(
                "{}",
                report_json(
                    &experiments::flux_towers::wet::pue::drought::recovery::carbon::season::report(
                    )?
                )?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "pue-carbon" => {
            let daily = match rest {
                [] => false,
                [flag] if flag == "--daily-control" => true,
                _ => return Err("usage: nature pue-carbon [--daily-control]".into()),
            };
            println!(
                "{}",
                report_json(
                    &experiments::flux_towers::wet::pue::drought::recovery::carbon::report(daily)?
                )?
            );
            Ok(())
        }
        [cmd] if cmd == "pue-recovery" => {
            println!(
                "{}",
                report_json(&experiments::flux_towers::wet::pue::drought::recovery::report()?)?
            );
            Ok(())
        }
        [cmd] if cmd == "physiology-coupling" => {
            println!(
                "{}",
                report_json(&experiments::flux_towers::wet::pue::drought::coupling::report()?)?
            );
            Ok(())
        }
        [cmd] if cmd == "bio-accuracy" => {
            println!(
                "{}",
                report_json(&experiments::flux_towers::wet::pue::drought::bio_accuracy::report()?)?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "seasonal-appearance" => {
            let (path, at) = match rest {
                [p] => (p.as_str(), None),
                [p, utc] => (p.as_str(), Some(utc.parse::<i64>()?)),
                _ => return Err("usage: nature seasonal-appearance SCENARIO [UTC]".into()),
            };
            let mut run = ecosim::living::Run::from_json(&read_scenario(path)?)?;
            if let Some(t) = at {
                run.seek(ecosim::Tick(t))?;
            }
            println!("{}", report_json(&run.seasonal_appearance()?)?);
            Ok(())
        }
        [cmd] if cmd == "pue-leaves" => {
            println!(
                "{}",
                report_json(&experiments::flux_towers::wet::pue::drought::leaves::report()?)?
            );
            Ok(())
        }
        [cmd] if cmd == "pue-drought" => {
            println!(
                "{}",
                report_json(&experiments::flux_towers::wet::pue::drought::report()?)?
            );
            Ok(())
        }
        [cmd] if cmd == "pue-water" => {
            println!(
                "{}",
                report_json(&experiments::flux_towers::wet::pue::report()?)?
            );
            Ok(())
        }
        [cmd] if cmd == "tower-temperature" => {
            println!(
                "{}",
                report_json(&experiments::flux_towers::temperature::report()?)?
            );
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "wet-weather-check" => {
            let transfer = match rest {
                [] => false,
                [flag] if flag == "--transfer" => true,
                _ => return Err("usage: nature wet-weather-check [--transfer]".into()),
            };
            println!(
                "{}",
                crate::report_json(&experiments::flux_towers::wet::report(transfer)?)?
            );
            Ok(())
        }
        [cmd, request] if cmd == "forecast-baseline" => {
            scoreboard::forecast_baseline(&read_scenario(request)?)
        }
        [cmd, rest @ ..] if cmd == "target-visibility" => {
            let (run, target_path) = match rest {
                [flag, archive, utc, target] if flag == "--archive" => {
                    let mut run = ecosim::living::Run::load(std::path::Path::new(archive))?;
                    let at = ecosim::Tick(utc.parse()?);
                    if at > run.state().at {
                        return Err("target visibility date is later than the saved cursor".into());
                    }
                    run.seek(at)?;
                    (run, target)
                }
                [scenario, target] if scenario != "--archive" => (
                    ecosim::living::Run::from_json(&read_scenario(scenario)?)?,
                    target,
                ),
                _ => {
                    return Err(
                        "usage: nature target-visibility (SCENARIO | --archive ARCHIVE UTC) TARGET_JSON"
                            .into(),
                    );
                }
            };
            let query: ecosim::living::SightlineTarget =
                serde_json::from_slice(&read_scenario(target_path)?)?;
            write_forest_report(run.target_visibility(&query, || false)?)
        }
        [cmd, rest @ ..] if cmd == "bed-coupling" => {
            let (run, beds_path, tail) = match rest {
                [flag, archive, utc, beds, tail @ ..] if flag == "--archive" && tail.len() <= 2 => {
                    let mut run = ecosim::living::Run::load(std::path::Path::new(archive))?;
                    let at = ecosim::Tick(utc.parse()?);
                    if at > run.state().at {
                        return Err("bed coupling date is later than the saved cursor".into());
                    }
                    run.seek(at)?;
                    (run, beds, tail)
                }
                [scenario, beds, tail @ ..] if scenario != "--archive" && tail.len() <= 2 => {
                    (ecosim::living::Run::from_json(&read_scenario(scenario)?)?, beds, tail)
                }
                _ => return Err("usage: nature bed-coupling (SCENARIO | --archive ARCHIVE UTC) BEDS_JSON [END_UTC_S [SAMPLE_SECONDS]]".into()),
            };
            let beds: Vec<ecosim::living::BedWateringTarget> =
                serde_json::from_slice(&read_scenario(beds_path)?)?;
            let end = tail
                .first()
                .map(|s| s.parse().map(ecosim::Tick))
                .transpose()?;
            let sample = tail.get(1).map(|s| s.parse()).transpose()?;
            write_forest_report(run.bed_coupling(&beds, end, sample, || false)?)
        }
        [cmd, archive, utc, bounds] if cmd == "planning-areas" => {
            let rectangles: Vec<ecosim::living::PlotRect> =
                serde_json::from_slice(&read_scenario(bounds)?)?;
            if rectangles.is_empty() {
                return Err("supply at least one planning rectangle".into());
            }
            let mut run = ecosim::living::Run::load(std::path::Path::new(archive))?;
            let at = ecosim::Tick(utc.parse()?);
            if at > run.state().at {
                return Err("planning areas require a committed archive date".into());
            }
            run.seek(at)?;
            let areas = run.planning_areas(&rectangles)?;
            write_forest_report(
                serde_json::json!({"format":"planning-areas","at":at,"scenario_sha256":run.input_hash(),
                "manifest_sha256":run.manifest_hash()?,"state_sha256":run.state().hash()?,
                "report_code_sha256":ecosim::checksum(include_bytes!("../../engine/src/management/planning_area.rs")),"areas":areas}),
            )
        }
        [cmd, archive, start, end, rest @ ..] if cmd == "community-turnover" && rest.len() <= 1 => {
            let run = ecosim::living::Run::load(std::path::Path::new(archive))?;
            let height = rest.first().map(|s| s.parse()).transpose()?.unwrap_or(0.);
            let report = run.community_turnover(
                ecosim::Tick(start.parse()?),
                ecosim::Tick(end.parse()?),
                height,
            )?;
            write_forest_report(report)
        }
        [cmd, archive, at, tail @ ..]
            if matches!(
                cmd.as_str(),
                "forest-stem-map"
                    | "forest-presence-map"
                    | "forest-richness-map"
                    | "forest-oldest-map"
            ) =>
        {
            use ecosim::living::ForestMapMetric;
            let ascii = tail.last().is_some_and(|s| s == "--ascii");
            let selection = &tail[..tail.len() - usize::from(ascii)];
            let metric = match (cmd.as_str(), selection) {
                ("forest-stem-map", []) => ForestMapMetric::Stems(None),
                ("forest-stem-map", [taxon]) => ForestMapMetric::Stems(Some(taxon.clone())),
                ("forest-presence-map", [taxon]) => ForestMapMetric::Presence(taxon.clone()),
                ("forest-oldest-map", []) => ForestMapMetric::Oldest(None),
                ("forest-oldest-map", [taxon]) => ForestMapMetric::Oldest(Some(taxon.clone())),
                ("forest-richness-map", []) => ForestMapMetric::Richness,
                _ => return Err("use forest-stem-map ARCHIVE UTC [TAXON], forest-presence-map ARCHIVE UTC TAXON, forest-richness-map ARCHIVE UTC or forest-oldest-map ARCHIVE UTC [TAXON], optionally followed by --ascii".into()),
            };
            let mut run = ecosim::living::Run::load(std::path::Path::new(archive))?;
            let at = ecosim::Tick(at.parse()?);
            if at > run.state().at {
                return Err("forest map is later than the saved cursor".into());
            }
            run.seek(at)?;
            let map = run.forest_inventory_map(&metric)?;
            if ascii {
                Ok(map.write_ascii(std::io::stdout().lock())?)
            } else {
                write_forest_report(map)
            }
        }
        [cmd, archive, at] if cmd == "community-census" => {
            let mut run = ecosim::living::Run::load(std::path::Path::new(archive))?;
            let at = ecosim::Tick(at.parse()?);
            if at > run.state().at {
                return Err("community census is later than the saved cursor".into());
            }
            run.seek(at)?;
            println!("{}", crate::report_json(&run.community_census()?)?);
            Ok(())
        }
        [cmd, archive, id, start, end] if cmd == "plant-water-use" => {
            let run = ecosim::living::Run::load(std::path::Path::new(archive))?;
            let report = run.plant_water_use(
                ecosim::uptake::PlantId(id.parse()?),
                ecosim::Tick(start.parse()?),
                ecosim::Tick(end.parse()?),
                || false,
            )?;
            println!("{}", crate::report_json(&report)?);
            Ok(())
        }
        [cmd, archive, sheet, tail @ ..] if cmd == "topsoil-assay" => {
            soil_survey::assay(archive, sheet, tail)
        }
        [cmd, archive, start, end] if cmd == "interval-balance" => {
            let run = ecosim::living::Run::load(std::path::Path::new(archive))?;
            let report =
                run.interval_balance(ecosim::Tick(start.parse()?), ecosim::Tick(end.parse()?))?;
            println!("{}", crate::report_json(&report)?);
            Ok(())
        }
        [cmd, archive, pop, start, end] if cmd == "habitat-census" => {
            let run = ecosim::living::Run::load(std::path::Path::new(archive))?;
            let end = ecosim::Tick(end.parse()?);
            if end > run.state().at {
                return Err("habitat census ends after the saved cursor".into());
            }
            let census =
                run.habitat_census(pop.parse()?, ecosim::Tick(start.parse()?), end, || false)?;
            use std::io::Write;
            let mut out = std::io::BufWriter::new(std::io::stdout().lock());
            serde_json::to_writer_pretty(
                &mut out,
                &ecosim::claim::labelled(&census, ecosim::claim::ClaimClass::Stated)?,
            )?;
            writeln!(out)?;
            Ok(out.flush()?)
        }
        [cmd, reference, managed, at] if cmd == "compare-branches" => {
            compare_branches(reference, managed, ecosim::Tick(at.parse()?))
        }
        [cmd, path, output @ ..] if cmd == "archive-reassess" => {
            let dest = match output {
                [] => None,
                [flag, path] if flag == "--export-scenario" => Some(std::path::Path::new(path)),
                _ => {
                    return Err(
                        "usage: nature archive-reassess FILE [--export-scenario NEW_FILE]".into(),
                    );
                }
            };
            let report =
                ecosim::living::Run::reassess_archive(std::path::Path::new(path), dest, || false)?;
            println!("{}", crate::report_json(&report)?);
            Ok(())
        }
        [cmd, path] if cmd == "archive-info" => {
            println!(
                "{}",
                crate::report_json(&ecosim::living::Run::archive_info(std::path::Path::new(
                    path
                ))?)?
            );
            Ok(())
        }
        [cmd, archive, at, plant, options @ ..] if cmd == "woody-structure" => {
            let mut run = ecosim::living::Run::load(std::path::Path::new(archive))?;
            let at = ecosim::Tick(at.parse()?);
            if at > run.state().at {
                return Err("woody observation exceeds saved cursor".into());
            }
            run.seek(at)?;
            let graph = run.woody_structure(ecosim::uptake::PlantId(plant.parse()?))?;
            let spread = match options {
                [] => None,
                [flag, height] if flag == "--spread-above" => Some(graph.spread_above(height.parse()?)?),
                _ => return Err("usage: nature woody-structure ARCHIVE UTC PLANT_ID [--spread-above CROWN_BASE_M]".into()),
            };
            let mut report = serde_json::json!({"scenario_sha256":run.input_hash(),
                "manifest_sha256":run.manifest_hash()?,"state_sha256":run.state().hash()?,"structure":graph});
            if let Some(spread) = spread {
                report["spread"] = serde_json::to_value(spread)?;
            }
            println!("{}", crate::report_json(&report)?);
            Ok(())
        }
        [cmd, archive, at, plant] if cmd == "root-zone-water" => soil_survey::root_zone_water(
            archive,
            ecosim::Tick(at.parse()?),
            ecosim::uptake::PlantId(plant.parse()?),
        ),
        [cmd, archive, at, east, north, top, bottom] if cmd == "soil-sample" => {
            soil_survey::sample(
                archive,
                ecosim::Tick(at.parse()?),
                [east.parse()?, north.parse()?],
                [top.parse()?, bottom.parse()?],
            )
        }
        [cmd, archive, at, layer, x, y, width, height] if cmd == "soil-window" => soil_window(
            archive,
            ecosim::Tick(at.parse()?),
            layer.parse()?,
            [x.parse()?, y.parse()?],
            [width.parse()?, height.parse()?],
        ),
        [cmd, archive, end, east, north, heights @ ..] if cmd == "light-profile" => archive_light(
            archive,
            None,
            ecosim::Tick(end.parse()?),
            ecosim::Metres(east.parse()?),
            ecosim::Metres(north.parse()?),
            heights,
        ),
        [cmd, path, east, north, height, sectors, bands] if cmd == "site-sky-view" => {
            let run = ecosim::living::Run::from_json(&read_scenario(path)?)?;
            let point = [east.parse()?, north.parse()?, height.parse()?].map(ecosim::Metres);
            let report = run.site_sky_view(point, sectors.parse()?, bands.parse()?, || false)?;
            println!("{}", crate::report_json(&report)?);
            Ok(())
        }
        [cmd, path, start, end, east, north, height, sample @ ..]
            if (cmd == "site-light" || cmd == "crown-paths") && sample.len() <= 1 =>
        {
            let point = [east.parse()?, north.parse()?, height.parse()?].map(ecosim::Metres);
            let sample = sample.first().map(|s| s.parse()).transpose()?;
            let (start, end) = (ecosim::Tick(start.parse()?), ecosim::Tick(end.parse()?));
            let report = if cmd == "crown-paths" {
                ecosim::living::Run::load(std::path::Path::new(path))?.crown_path_exposure(
                    start,
                    end,
                    point,
                    sample,
                    || false,
                )?
            } else {
                ecosim::living::Run::from_json(&read_scenario(path)?)?.site_light_exposure(
                    start,
                    end,
                    point,
                    sample,
                    || false,
                )?
            };
            println!("{}", crate::report_json(&report)?);
            Ok(())
        }
        [cmd, archive, start, end, east, north, heights @ ..] if cmd == "light-exposure" => {
            archive_light(
                archive,
                Some(ecosim::Tick(start.parse()?)),
                ecosim::Tick(end.parse()?),
                ecosim::Metres(east.parse()?),
                ecosim::Metres(north.parse()?),
                heights,
            )
        }
        [cmd, archive, at, path] if cmd == "forest-marking" => {
            let mut run = ecosim::living::Run::load(std::path::Path::new(archive))?;
            let at = ecosim::Tick(at.parse()?);
            if at > run.state().at {
                return Err("forest marking is later than the saved cursor".into());
            }
            run.seek(at)?;
            write_forest_report(run.forest_marking_report(std::path::Path::new(path))?)
        }
        [cmd, archive, at, path] if cmd == "plan-events" => {
            preview_plan(archive, ecosim::Tick(at.parse()?), path)
        }
        [cmd, path] if cmd == "profile-run" => profile_run(path),
        [cmd, path, years @ ..] if cmd == "growth-summary" => growth_summary(path, years),
        [cmd, path, part] if cmd == "archive-extract" => {
            Ok(ecosim::living::Run::extract_archive_part(
                std::path::Path::new(path),
                part,
                std::io::stdout().lock(),
            )?)
        }
        [cmd, path, start, end, bins] if cmd == "weather-timeline" => {
            let bytes = read_scenario(path)?;
            let garden = forcing_garden(&bytes)?;
            let bins = garden.weather_timeline(
                ecosim::Tick(start.parse()?),
                ecosim::Tick(end.parse()?),
                bins.parse()?,
            )?;
            println!(
                "{}",
                crate::report_json(&serde_json::json!({"format":"weather-timeline",
                "input_sha256":ecosim::checksum(&bytes),"plot_site":garden.site(),"source":garden.forcing_source(),"bins":bins}))?
            );
            Ok(())
        }
        [cmd, path] if cmd == "wind-rose" => wind_rose(&read_scenario(path)?, None),
        [cmd, path, start, end] if cmd == "wind-rose" => wind_rose(
            &read_scenario(path)?,
            Some((ecosim::Tick(start.parse()?), ecosim::Tick(end.parse()?))),
        ),
        [cmd, path, time] if cmd == "forcing" => {
            forcing(&read_scenario(path)?, ecosim::Tick(time.parse()?))
        }
        [cmd] if cmd == "roof-check" => {
            println!("{}", crate::report_json(&experiments::roof::report()?)?);
            Ok(())
        }
        [cmd] if cmd == "pearson-survival" => write_forest_report(experiments::pearson::report()?),
        [cmd, flag] if cmd == "pearson-survival" && flag == "--transfer" => {
            write_forest_report(experiments::pearson::transfer()?)
        }
        [cmd, flag, arm] if cmd == "pearson-survival" && flag == "--scenario" => {
            use std::io::Write;
            Ok(std::io::stdout()
                .lock()
                .write_all(&experiments::pearson::scenario(arm)?)?)
        }
        [cmd] if cmd == "stem-partition-check" => {
            write_forest_report(experiments::harvest_partition::report()?)
        }
        [cmd] if cmd == "biomass-check" => {
            println!("{}", crate::report_json(&experiments::biomass::report()?)?);
            Ok(())
        }
        [cmd] if cmd == "models" => {
            for spec in ecosim::MODELS {
                println!("{}\t{}\t{}", spec.id, spec.title, spec.source);
            }
            Ok(())
        }
        [cmd, id] if cmd == "model" => {
            println!("{}", serde_json::to_string_pretty(ecosim::model_spec(id)?)?);
            Ok(())
        }
        [cmd, scene, hdr, source] if cmd == "import-terrain" => {
            let data = ecosim::terrain_raster::import(
                &read_scenario(scene)?,
                std::path::Path::new(hdr),
                source,
            )?;
            std::io::Write::write_all(&mut std::io::stdout().lock(), &data)?;
            Ok(())
        }
        [cmd, source @ .., id, trial, out] if cmd == "derive-leaf" => {
            use ecosim::living::Run;
            let parent = match source {
                [scene] => Run::from_json(&read_scenario(scene)?)?,
                [flag, archive] if flag == "--archive" => Run::load(std::path::Path::new(archive))?,
                _ => return Err(
                    "derive-leaf expects SCENARIO or --archive PARENT_ARCHIVE, then ID TRIAL OUT"
                        .into(),
                ),
            };
            Ok(parent.save_leaf_trial(
                std::path::Path::new(out),
                id.parse()?,
                serde_json::from_slice::<ecosim::living::LeafTrial<ecosim::botany::LeafCurve>>(
                    &read_limited(trial, 1024 * 1024)?,
                )?,
            )?)
        }
        [cmd, archive, id, trial, at] if cmd == "compare-leaf-trial" => {
            let parent = ecosim::living::Run::load(std::path::Path::new(archive))?;
            let hypothesis = serde_json::from_slice::<
                ecosim::living::LeafTrial<ecosim::botany::LeafCurve>,
            >(&read_limited(trial, 1024 * 1024)?)?;
            let report = parent.compare_leaf_trial(
                id.parse()?,
                &hypothesis,
                ecosim::Tick(at.parse()?),
                || false,
            )?;
            println!("{}", crate::report_json(&report)?);
            Ok(())
        }
        [cmd, path, time] if cmd == "surface-nitrogen" => {
            nutrient_resolution::field(&read_scenario(path)?, ecosim::Tick(time.parse()?))
        }
        [cmd] if cmd == "nutrient-resolution" => {
            nutrient_resolution::study(include_bytes!("../../../data/nutrient-tiles.json"))
        }
        [cmd, path] if cmd == "nutrient-resolution" => {
            nutrient_resolution::study(&read_scenario(path)?)
        }
        [cmd] if cmd == "species" => species::print(species::NATIVE, None),
        [cmd, path] if cmd == "species" => species::print(&read_scenario(path)?, None),
        [cmd, path, flag, ppfd] if cmd == "species" && flag == "--ppfd" => {
            species::print(&read_scenario(path)?, Some(ppfd.parse()?))
        }
        [cmd, rest @ ..] if cmd == "species-library" => species::print_library(rest),
        [cmd, scenario, events, archive] if cmd == "manage" => {
            manage(scenario, None, events, archive)
        }
        [cmd, source, time, events, archive] if cmd == "branch" => {
            manage(source, Some(ecosim::Tick(time.parse()?)), events, archive)
        }
        [cmd, scene, path, source, period, support] if cmd == "import-soil-water" => {
            soil_survey::import(
                &read_scenario(scene)?,
                &read_limited(path, 4 * 1024 * 1024)?,
                source,
                period,
                support,
            )
        }
        [cmd, scene, path, basis] if cmd == "import-carbon" => carbon_inventory::import(
            &read_scenario(scene)?,
            &read_limited(path, 1024 * 1024)?,
            &read_limited(basis, 1024 * 1024)?,
        ),
        [cmd, scene, path, source, period, flag, lat, lon]
            if cmd == "import-inventory" && flag == "--wgs84-origin" =>
        {
            inventory::import_geographic(
                &read_scenario(scene)?,
                &read_limited(path, 1024 * 1024)?,
                source,
                period,
                ecosim::geodesy::Wgs84Point {
                    latitude_deg: lat.parse()?,
                    longitude_deg: lon.parse()?,
                },
            )
        }
        [cmd, scene, path, source, period] if cmd == "import-inventory" => inventory::import(
            &read_scenario(scene)?,
            &read_limited(path, 1024 * 1024)?,
            source,
            period,
        ),
        [cmd, scene] if cmd == "inventory" => inventory::inspect(&read_scenario(scene)?),
        [cmd, scene, path, source] if cmd == "import-dbh-history" => {
            use std::io::Write;
            let bytes = inventory::with_dbh_history(
                &read_scenario(scene)?,
                &read_limited(path, 1024 * 1024)?,
                source,
            )?;
            Ok(std::io::stdout().lock().write_all(&bytes)?)
        }
        [cmd, scene, flag, target] if cmd == "inventory" && flag == "--growth-at" => {
            let run = ecosim::living::Run::from_json(&read_scenario(scene)?)?;
            let at = ecosim::Tick(target.parse()?);
            let rows = run.previous_interval_dbh(at)?;
            let tagged: usize = run
                .initial_inventories()
                .iter()
                .map(|g| g.stems.len())
                .sum();
            let calibration_status = run
                .growth_calibration()
                .map_or("uncalibrated_needs_local_trees", |c| c.status.as_str());
            write_forest_report(serde_json::json!({
                "method":"previous_interval", "forecast_kind":"observational_baseline",
                "scenario_sha256":run.input_hash(), "forecast_at_utc_s":at,
                "mechanistic_growth_calibration_status": calibration_status,
                "mechanistic_growth_calibration": run.growth_calibration(),
                "assumption":"The stem survives and continues its measured diameter trend.",
                "tagged_stems_without_paired_visits":tagged - rows.len(), "stems":rows
            }))
        }
        [cmd, scene, spec] if cmd == "apply-site-knowledge" => {
            site_knowledge::apply_site_knowledge(
                &read_scenario(scene)?,
                &read_limited(spec, 1024 * 1024)?,
            )
        }
        [cmd, scene] if cmd == "fit-growth-pace" => {
            site_knowledge::fit_growth_pace(&read_scenario(scene)?, None)
        }
        [cmd, scene, flag, out] if cmd == "fit-growth-pace" && flag == "--out" => {
            site_knowledge::fit_growth_pace(&read_scenario(scene)?, Some(out))
        }
        [cmd, archive, csv, source] if cmd == "census-check" => {
            recensus::print(archive, &read_limited(csv, 4 * 1024 * 1024)?, source)
        }
        [cmd, scene, wban, file, url, flags @ ..]
            if cmd == "import-uscrn-hourly" && (flags.is_empty() || flags == ["--align-step"]) =>
        {
            let raw = read_limited(file, 4 * 1024 * 1024)?;
            let bytes =
                uscrn_hourly::import(&read_scenario(scene)?, wban, &raw, url, !flags.is_empty())?;
            Ok(std::io::Write::write_all(
                &mut std::io::stdout().lock(),
                &bytes,
            )?)
        }
        [cmd] if cmd == "station-garden" => uscrn_hourly::print(false),
        [cmd, flag] if cmd == "station-garden" && flag == "--scenario" => uscrn_hourly::print(true),
        [cmd] if cmd == "seasonal" => seasonal::print(seasonal::DEMO),
        [cmd, path] if cmd == "seasonal" => seasonal::print(&read_scenario(path)?),
        [cmd] if cmd == "site-weather" => site_weather::print(&[]),
        [cmd, a, b] if cmd == "site-weather" => site_weather::print(&[a, b]),
        [cmd] if cmd == "site-growth" => site_growth::structure::print(false),
        [cmd, flag] if cmd == "site-growth" && flag == "--scenario" => {
            site_growth::structure::print(true)
        }
        [cmd] if cmd == "nitrogen" => nitrogen(),
        [cmd] if cmd == "reproduce-soil-training" => experiments::soil_training(),
        [cmd] if cmd == "burnley-irrigation" => experiments::burnley::report(false),
        [cmd, opt] if cmd == "burnley-irrigation" && opt == "--scenario" => {
            experiments::burnley::report(true)
        }
        [cmd] if cmd == "water-season-check" => experiments::season_transfer(),
        [cmd] if cmd == "living-water-check" => experiments::july(None),
        [cmd, flag, id] if cmd == "living-water-check" && flag == "--scenario" => {
            experiments::july(Some(id))
        }
        [cmd] if cmd == "reliability" => experiments::reliability::print(false),
        [cmd, flag] if cmd == "reliability" && flag == "--json" => {
            experiments::reliability::print(true)
        }
        [cmd] if cmd == "growth-water" => {
            println!("{}", report_json(&planting::juvenile::water::report()?)?);
            Ok(())
        }
        [cmd] if cmd == "juvenile-check" => {
            println!("{}", crate::report_json(&planting::juvenile::report()?)?);
            Ok(())
        }
        [cmd] if cmd == "trema-transfer" => {
            println!(
                "{}",
                crate::report_json(&site_growth::transfer::report(
                    &site_growth::structure::report()?
                )?)?
            );
            Ok(())
        }
        [cmd, opt] if cmd == "survival-check" && opt == "--recent" => {
            println!(
                "{}",
                crate::report_json(&experiments::survival::recent_interval()?)?
            );
            Ok(())
        }
        [cmd] if cmd == "survival-check" => {
            println!("{}", crate::report_json(&experiments::survival::report()?)?);
            Ok(())
        }
        [cmd, archive, at, edges @ ..] if cmd == "stand-census" => {
            stand_resolution::census(archive, ecosim::Tick(at.parse()?), edges)
        }
        [cmd, flag, mode] if cmd == "stand-resolution" && flag == "--scenario" => {
            serde_json::to_writer(std::io::stdout().lock(), &stand_resolution::scenario(mode)?)?;
            Ok(())
        }
        [cmd] if cmd == "stand-resolution" => {
            println!("{}", crate::report_json(&stand_resolution::report()?)?);
            Ok(())
        }
        [cmd] if cmd == "fair-hill-light" => {
            println!(
                "{}",
                crate::report_json(&experiments::fair_hill::report()?)?
            );
            Ok(())
        }
        [cmd, flag, date] if cmd == "fair-hill-light" && flag == "--scenario" => {
            experiments::fair_hill::export(date, false)
        }
        [cmd, flag, date, wood]
            if cmd == "fair-hill-light" && flag == "--scenario" && wood == "--with-wood" =>
        {
            experiments::fair_hill::export(date, true)
        }
        [cmd] if cmd == "diffuse-sky" => {
            println!("{}", report_json(&experiments::diffuse::report()?)?);
            Ok(())
        }
        [cmd, file, east, north, height] if cmd == "diffuse-sky" => {
            use ecosim::{Metres, living::Run};
            let run = Run::from_json(&read_scenario(file)?)?;
            let sky = run.diffuse_sky(
                Metres(east.parse()?),
                Metres(north.parse()?),
                Metres(height.parse()?),
            )?;
            println!("{}", report_json(&sky)?);
            Ok(())
        }
        [cmd] if cmd == "tree-shade" => {
            println!(
                "{}",
                crate::report_json(&experiments::gothenburg::report()?)?
            );
            Ok(())
        }
        [cmd] if cmd == "orchard-cover" => {
            println!(
                "{}",
                crate::report_json(&experiments::orchard_cover::report()?)?
            );
            Ok(())
        }
        [cmd] if cmd == "orchard-light" => {
            println!(
                "{}",
                crate::report_json(&experiments::orchard_light::report()?)?
            );
            Ok(())
        }
        [cmd] if cmd == "psii-check" => {
            println!("{}", crate::report_json(&experiments::psii::report()?)?);
            Ok(())
        }
        [cmd, flag, case] if cmd == "psii-check" && flag == "--scenario" => {
            write_forest_report(experiments::psii::scenario(case)?)
        }
        [cmd] if cmd == "chamber-water" => {
            println!(
                "{}",
                crate::report_json(&experiments::chamber_water_report()?)?
            );
            Ok(())
        }
        [cmd, flag, id] if cmd == "chamber-water" && flag == "--scenario" => {
            experiments::chamber_water::export(id.parse()?)
        }
        [cmd] if cmd == "crown-check" => {
            println!("{}", crate::report_json(&experiments::crown::report()?)?);
            Ok(())
        }
        [cmd, flag] if cmd == "bird-flight-check" && flag == "--scenario" => {
            Ok(std::io::Write::write_all(
                &mut std::io::stdout().lock(),
                &experiments::bird_flights::scenario()?,
            )?)
        }
        [cmd] if cmd == "bird-flight-check" => {
            println!(
                "{}",
                crate::report_json(&experiments::bird_flights::report()?)?
            );
            Ok(())
        }
        [cmd] if cmd == "litter-check" => {
            println!("{}", crate::report_json(&experiments::litter::report()?)?);
            Ok(())
        }
        [cmd] if cmd == "pollination-check" => {
            println!(
                "{}",
                crate::report_json(&experiments::pollination::report()?)?
            );
            Ok(())
        }
        [cmd, flag, id] if cmd == "pollination-check" && flag == "--scenario" => {
            experiments::pollination::florida::export(id)
        }
        [cmd] if cmd == "field-check" => experiments::print(),
        [cmd, path] if cmd == "field-check-hf224" => experiments::harvard(path),
        [cmd] if cmd == "evaluate-leaf" => leaf_evaluation::print(ecosim::living::DEMO),
        [cmd, path] if cmd == "evaluate-leaf" => leaf_evaluation::print(&read_scenario(path)?),
        [cmd, path] if cmd == "ensemble-fields" => {
            ensemble::fields::export(std::path::Path::new(path))
        }
        [cmd, path] if cmd == "ensemble" => ensemble::study(std::path::Path::new(path)),
        [cmd] if cmd == "resolution" => resolution::study(ecosim::living::DEMO, false, &[]),
        [cmd, path, seeds, widths @ ..]
            if cmd == "demographic-resolution" && !widths.is_empty() =>
        {
            write_forest_report(resolution::demographic::report(
                &read_scenario(path)?,
                seeds,
                widths,
            )?)
        }
        [cmd, option] if cmd == "resolution" && option == "--average-soil" => {
            resolution::study(ecosim::living::DEMO, true, &[])
        }
        [cmd, option, path, widths @ ..] if cmd == "resolution" && option == "--average-soil" => {
            resolution::study(&read_scenario(path)?, true, widths)
        }
        [cmd, path, widths @ ..] if cmd == "resolution" => {
            resolution::study(&read_scenario(path)?, false, widths)
        }
        [cmd, path, width] if cmd == "regrid" => {
            resolution::export_grid(&read_scenario(path)?, width.parse()?)
        }
        [cmd] if cmd == "convergence" => convergence(ecosim::living::DEMO),
        [cmd, path] if cmd == "convergence" => convergence(&read_scenario(path)?),
        [cmd, path] if cmd == "export-history" => export_history(path),
        [cmd, ..]
            if matches!(
                cmd.as_str(),
                "living" | "compare" | "save-living" | "replay"
            ) =>
        {
            living_run(&args)
        }
        [cmd] if cmd == "garden" => garden(
            include_bytes!("../../../data/garden.json"),
            ecosim::Tick(1718971200),
        ),
        [cmd, path, tick] if cmd == "garden" => {
            let bytes = read_scenario(path)?;
            garden(&bytes, ecosim::Tick(tick.parse()?))
        }
        [cmd, dose, best, chosen] if cmd == "watering-regret" => {
            write_forest_report(ecosim::living::WateringRegret::evaluate(
                dose.parse()?,
                best.parse()?,
                chosen.parse()?,
            )?)
        }
        _ => {
            eprintln!("{}", usage::message(args.first().map(String::as_str)));
            std::process::exit(1)
        }
    }
}
fn forcing_garden(bytes: &[u8]) -> Result<ecosim::garden::Garden, Box<dyn std::error::Error>> {
    let input: serde_json::Value = serde_json::from_slice(bytes)?;
    let environment = input.get("environment").unwrap_or(&input);
    Ok(ecosim::garden::Garden::from_json(&serde_json::to_vec(
        environment,
    )?)?)
}
fn wind_rose(
    bytes: &[u8],
    window: Option<(ecosim::Tick, ecosim::Tick)>,
) -> Result<(), Box<dyn std::error::Error>> {
    let garden = forcing_garden(bytes)?;
    let (start, end) = window.unwrap_or((garden.start(), garden.end_exclusive()));
    println!(
        "{}",
        crate::report_json(&serde_json::json!({
            "format":"wind-rose","input_sha256":ecosim::checksum(bytes),"plot_site":garden.site(),
            "source":garden.forcing_source(),"rose":garden.wind_rose(start,end)?,
        }))?
    );
    Ok(())
}
fn forcing(bytes: &[u8], at: ecosim::Tick) -> Result<(), Box<dyn std::error::Error>> {
    let garden = forcing_garden(bytes)?;
    let interval = garden.weather_at_boundary(at)?;
    println!(
        "{}",
        crate::report_json(&serde_json::json!({
            "format":"forcing-observation","at":at,"input_sha256":ecosim::checksum(bytes),
            "environment_model":garden.model(),"plot_site":garden.site(),"source":garden.forcing_source(),
            "interval":interval, "vapour_pressure":interval.vapour_pressure()?,
            "coverage":garden.weather_coverage(), "coverage_utc":[garden.start(),garden.end_exclusive()]
        }))?
    );
    Ok(())
}
fn garden(bytes: &[u8], time: ecosim::Tick) -> Result<(), Box<dyn std::error::Error>> {
    let garden = ecosim::garden::Garden::from_json(bytes)?;
    let frame = garden.frame(time)?;
    println!("Computed solar, shade and water results. Stated times, weather and identifiers.");
    println!(
        "{} (synthetic demo, experimental solar geometry)\ninput SHA-256 {}\nUnix second {}",
        garden.model(),
        ecosim::checksum(bytes),
        time.0
    );
    println!(
        "sun elevation {:.2} degrees; geometric daylight {:.2} hours",
        frame.sun.up.clamp(-1., 1.).asin().to_degrees(),
        frame.sun.geometric_daylight_hours
    );
    println!(
        "shadowed ground samples {} of {}; horizontal PPFD range {:.2} to {:.2} µmol m⁻² s⁻¹",
        frame.shadowed.iter().filter(|x| **x).count(),
        frame.shadowed.len(),
        frame
            .horizontal_ppfd
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min),
        frame.horizontal_ppfd.iter().copied().fold(0., f64::max)
    );
    if let Some(k) = frame.air.and_then(|a| a.dry_bulb_k) {
        println!("air {:.2} °C", k - 273.15);
    }
    if let Some(rh) = frame.air.and_then(|a| a.relative_humidity) {
        println!("RH {:.1}%", 100. * rh);
    }
    if let Some(vp) = frame.vapour_pressure {
        println!("vapour pressure deficit {:.3} kPa", vp.deficit_pa / 1000.);
    }
    if let Some(w) = frame.global_shortwave_w_m2 {
        println!("global shortwave {w:.1} W/m²");
    }
    println!("wind toward east/north {:?} m/s", frame.wind_toward_m_s);
    println!(
        "rain {:.6} m³; deep drainage {:.6} m³; water residual {:.3e} m³",
        frame.rain_m3, frame.drainage_m3, frame.water_residual_m3
    );
    for grant in &frame.uptake {
        println!(
            "plant {} at {}: received {:.6} of {:.6} m³ from cell {}",
            grant.plant.0, grant.at.0, grant.received_m3, grant.requested_m3, grant.cell.0
        );
    }
    Ok(())
}

fn archive_light(
    archive: &str,
    window_start: Option<ecosim::Tick>,
    end: ecosim::Tick,
    east: ecosim::Metres,
    north: ecosim::Metres,
    heights: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let point = heights.first().is_some_and(|s| s == "--point");
    let rest = &heights[usize::from(point)..];
    let (omit, heights) = match rest {
        [flag, id, rest @ ..] if flag == "--omit-plant" => {
            (Some(ecosim::uptake::PlantId(id.parse()?)), rest)
        }
        _ => (None, rest),
    };
    let sensor = ecosim::living::CrownSensor { point, omit };
    let heights = heights
        .iter()
        .map(|h| h.parse().map(ecosim::Metres))
        .collect::<Result<Vec<_>, _>>()?;
    let mut run = ecosim::living::Run::load(std::path::Path::new(archive))?;
    if end > run.state().at || end <= run.garden().start() {
        return Err("light profile requires an interval inside the saved history".into());
    }
    let mut report = if let Some(start) = window_start {
        run.seek(start)?;
        let exposure = run.crown_exposure_with(end, east, north, &heights, sensor)?;
        serde_json::json!({"format":"crown-light-exposure","exposure_units":"mol photons m⁻²","exposure":exposure})
    } else {
        let start = end
            .0
            .checked_sub(run.step_seconds())
            .ok_or("interval start outside time range")?;
        run.seek(ecosim::Tick(start))?;
        let profile = run.crown_profile_with(east, north, &heights, sensor)?;
        serde_json::json!({"format":"crown-light-profile","ppfd_units":"µmol photons m⁻² s⁻¹","profile":profile})
    };
    report["scenario_sha256"] = run.input_hash().into();
    report["manifest_sha256"] = run.manifest_hash()?.into();
    if point || omit.is_some() {
        report["stated"] =
            serde_json::json!({"support":if point {"point"} else {"pixel"},"omitted_plant":omit});
        report["format"] = if window_start.is_some() {
            "crown-sensor-exposure"
        } else {
            "crown-sensor-profile"
        }
        .into();
    }
    report["interval_start_state_sha256"] = run.state().hash()?.into();
    println!("{}", crate::report_json(&report)?);
    Ok(())
}

fn soil_window(
    archive: &str,
    at: ecosim::Tick,
    layer: u32,
    first: [u32; 2],
    size: [u32; 2],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut run = ecosim::living::Run::load(std::path::Path::new(archive))?;
    if at > run.state().at {
        return Err("requested window is later than the saved cursor".into());
    }
    run.seek(at)?;
    let sample = run.soil_water_snapshot();
    let depths: Vec<_> = sample.depths_m(layer, first, size)?.collect();
    let report = serde_json::json!({
        "at_utc_s":at, "scenario_sha256":run.input_hash(), "manifest_sha256":run.manifest_hash()?, "state_sha256":run.state().hash()?,
        "grid":sample.grid(), "first_cell_east_north":first, "size_cells":size, "layer":layer,
        "layer_bottom_m":run.layer_bottoms_m().get(layer as usize), "water_depth_m":depths,
        "support":"Equivalent water depth per reporting cell, west to east in rows from south to north."
    });
    println!("{}", crate::report_json(&report)?);
    Ok(())
}

/// Measure the same committed timeline as the interactive engine in a fresh CLI process.
fn profile_run(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    use std::time::Instant;
    let start = Instant::now();
    let mut run = ecosim::living::Run::from_json(&read_scenario(path)?)?;
    let load_ms = start.elapsed().as_secs_f64() * 1000.;
    let load_peak_kib = process_peak_rss_kib();
    let end = run.garden().end_exclusive();
    let steps = (end.0 - run.garden().start().0) / run.step_seconds();
    let clock = Instant::now();
    run.seek(end)?;
    let advance_ms = clock.elapsed().as_secs_f64() * 1000.;
    let peak = process_peak_rss_kib();
    println!(
        "{}",
        crate::report_json(&serde_json::json!({
            "scenario_sha256":run.input_hash(), "closing_state_sha256":run.state().hash()?,
            "cells":run.garden().grid().cells()?, "steps":steps, "load_ms":load_ms, "advance_ms":advance_ms,
            "max_replay_work":run.replay_budget().0.get(),
            "load_peak_rss_kib":load_peak_kib, "process_peak_rss_kib":peak
        }))?
    );
    Ok(())
}

fn living_run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    use ecosim::{
        Tick,
        living::{Action, DEMO, Event, Run},
    };
    let mut run=match args{
        [cmd,path] if cmd=="replay"=>Run::load(std::path::Path::new(path))?,
        [cmd,path,tick] if cmd=="living"=>{
            let bytes = read_scenario(path)?;
            let mut r=Run::from_json(&bytes)?;r.seek(Tick(tick.parse()?))?;r
        }
        [cmd] if cmd=="living"||cmd=="compare"=>Run::from_json(DEMO)?,
        [cmd,_,source] if cmd=="save-living"=>Run::from_json(&read_scenario(source)?)?,
        [cmd,_] if cmd=="save-living"=>Run::from_json(DEMO)?,
        _=>return Err("usage: nature living [SCENARIO.json UNIX_SECOND] | compare | save-living FILE [SCENARIO.json] | replay FILE".into())
    };
    let end = run.garden().end_exclusive();
    if args[0] == "compare" {
        let fork_at = Tick(run.garden().start().0 + 86400);
        run.seek(fork_at)?;
        let mut watered = run.fork(fork_at)?;
        watered.schedule(Event {
            at: Tick(fork_at.0 + run.step_seconds()),
            sequence: watered.next_sequence()?,
            action: Action::Irrigate {
                cell: ecosim::CellId(7),
                volume_m3: 0.02,
            },
        })?;
        for (name, branch) in [("baseline", &mut run), ("extra irrigation", &mut watered)] {
            branch.seek(end)?;
            println!("{name}");
            report(branch)?;
        }
    } else {
        if args.len() == 1 || args[0] == "save-living" {
            run.seek(end)?;
        }
        if args[0] == "save-living" {
            run.save(std::path::Path::new(&args[1]))?;
        }
        report(&run)?;
    }
    Ok(())
}
fn nitrogen() -> Result<(), Box<dyn std::error::Error>> {
    use ecosim::living::Run;
    let mut baseline = Run::from_json(include_bytes!("../../../data/nitrogen.json"))?;
    let fork_at = ecosim::Tick(baseline.garden().start().0 + baseline.step_seconds());
    baseline.seek(fork_at)?;
    println!("Computed nitrogen balances, mg N. All flux requests are prescribed.");
    for (label, plan) in [
        (
            "Residue retained",
            include_bytes!("../../../data/nitrogen-retain.json").as_slice(),
        ),
        (
            "Whole plant exported",
            include_bytes!("../../../data/nitrogen-export.json").as_slice(),
        ),
    ] {
        let mut run = baseline.fork(fork_at)?;
        run.schedule_many(serde_json::from_slice(plan)?)?;
        run.seek(run.garden().end_exclusive())?;
        println!("{label}");
        report(&run)?;
    }
    Ok(())
}

fn compare_branches(
    reference: &str,
    managed: &str,
    at: ecosim::Tick,
) -> Result<(), Box<dyn std::error::Error>> {
    let pair = {
        let mut reference = ecosim::living::Run::load(std::path::Path::new(reference))?;
        let mut managed = reference.load_related(std::path::Path::new(managed), || false)?;
        if at > reference.state().at || at > managed.state().at {
            return Err(ecosim::Error::Invalid("comparison is later than the saved cursor").into());
        }
        reference.seek(at)?;
        managed.seek(at)?;
        ecosim::comparison::BranchComparison::new(&reference, &managed)?
    };
    use std::io::Write;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    serde_json::to_writer_pretty(
        &mut out,
        &ecosim::claim::labelled(&pair.report()?, ecosim::claim::ClaimClass::Computed)?,
    )?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}

fn preview_plan(
    archive: &str,
    at: ecosim::Tick,
    path: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    use ecosim::living::{PlanChange, Run};
    let parent = Run::load(std::path::Path::new(archive))?;
    let mut branch = parent.fork(at)?;
    let change = branch.read_plan_change(std::path::Path::new(path))?;
    let additions = match &change {
        PlanChange::Add(events) => Some(serde_json::to_string_pretty(events)?),
        PlanChange::Revise(_) => None,
    };
    branch.apply_plan_interruptible(change, || false)?;
    let preview = match additions {
        Some(events) => events,
        None => serde_json::to_string_pretty(
            &serde_json::json!({"format":"schedule-preview", "fork_at":at,
            "source_manifest_sha256":parent.manifest_hash()?, "revised_manifest_sha256":branch.manifest_hash()?, "events":branch.events()}),
        )?,
    };
    println!("{preview}");
    Ok(())
}

fn manage(
    source: &str,
    at: Option<ecosim::Tick>,
    events: &str,
    archive: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    use ecosim::living::Run;
    if let Ok(out) = std::fs::canonicalize(archive)
        && (out == std::fs::canonicalize(source)? || out == std::fs::canonicalize(events)?)
    {
        return Err("archive output must be separate from inputs".into());
    }
    let baseline = match at {
        Some(_) => Run::load(std::path::Path::new(source))?,
        None => Run::from_json(&read_scenario(source)?)?,
    };
    let mut managed = baseline.fork(at.unwrap_or_else(|| baseline.garden().start()))?;
    let change = managed.read_plan_change(std::path::Path::new(events))?;
    managed.apply_plan_interruptible(change, || false)?;
    managed.seek(managed.garden().end_exclusive())?;
    managed.save(std::path::Path::new(archive))?;
    report(&managed)
}
fn report(run: &ecosim::living::Run) -> Result<(), Box<dyn std::error::Error>> {
    println!(
        "Computed water, light, fluxes and balances. Calibrated plant dimensions and stocks unless stated by the plan. Stated times, identifiers, populations, reproduction and management."
    );
    let s = run.state();
    let b = &s.budget;
    println!(
        "{} ({}) at {}\nmanifest {}\nstate {}",
        run.model(),
        if run.leaf_profiles().is_empty() && run.direct_leaf_profiles().is_empty() {
            "experimental scenario-level leaf response"
        } else {
            "experimental leaf profiles"
        },
        s.at.0,
        run.manifest_hash()?,
        s.hash()?
    );
    if let Some(stores) = &s.physical_water_m3 {
        println!(
            "{} (experimental), {} soil water stores",
            ecosim::living::FOOTPRINT_MODEL,
            stores.len()
        );
    }
    println!(
        "water m³: rain {:.6}, irrigation {:.6}, transpiration {:.6}, drainage {:.6}, residual {:.3e}",
        b.rain_m3, b.irrigation_m3, b.transpiration_m3, b.drainage_m3, b.water_residual_m3
    );
    if b.wet_weather.is_some() {
        println!(
            "wet weather m³: canopy storage {:.6}, canopy evaporation {:.6}, soil evaporation including wet surface {:.6}",
            b.retained_rain_m3(),
            b.canopy_evaporation_m3(),
            b.soil_evaporation_m3.unwrap_or(0.)
        );
    }
    println!(
        "carbon mol C: assimilation {:.6}, respiration {:.6}, imported {:.6}, harvest {:.6}, residual {:.3e}",
        b.assimilation_mol_c,
        b.respiration_mol_c,
        b.imported_mol_c,
        b.harvest_mol_c,
        b.carbon_residual_mol_c
    );
    if let Some(surface) = &b.surface_water {
        println!(
            "surface water (m³) · unadmitted rain {:.6}, unresolved drydown {:.6}, uptake credited {:.6}",
            surface.unadmitted_rain_m3,
            surface.unresolved_drydown_m3,
            surface.drydown_covered_by_uptake_m3
        );
    }
    if let Some(roof) = &b.roof_water {
        println!(
            "roof rainfall (m³) · routed to soil {:.6}, discharged outside {:.6}",
            roof.runon_m3, roof.exported_m3
        );
    }
    if let Some(sample) = &s.crown_light {
        let range = sample
            .ground_ppfd
            .iter()
            .fold((f64::INFINITY, 0_f64), |(lo, hi), &p| {
                (lo.min(p), hi.max(p))
            });
        println!(
            "Below-crown PPFD at {} across {} by {} samples {:.2} to {:.2} µmol m⁻² s⁻¹, clipped crown projection {:.5} m²",
            sample.midpoint.0,
            sample.grid.columns,
            sample.grid.rows,
            range.0,
            range.1,
            sample.clipped_projection_m2
        );
    }
    if let Some(light) = &s.photons {
        println!(
            "photons (mol) incident {:.6}, assigned to leaves {:.6}, unassigned {:.6}",
            light.incident_mol, light.assigned_to_leaves_mol, light.unassigned_mol
        );
        if light.intercepted_by_wood_mol > 0. {
            println!(
                "   Intercepted by wood {:.6} mol photons",
                light.intercepted_by_wood_mol
            );
        }
    }
    if let Some(n) = &s.nitrogen {
        println!(
            "tracked nitrogen (mg N): fixed {}, applied {}, mineralized {}, total uptake {}, exported {}, residual {}",
            n.fixed_mg_n,
            n.applied_mg_n,
            n.mineralized_mg_n,
            n.uptake_mg_n,
            n.exported_mg_n,
            n.residual_mg_n(&s.plants)
        );
        if n.in_seeds_mg_n > 0 {
            println!("  seed pools hold {} mg tracked N", n.in_seeds_mg_n);
        }
        let support = if run.nitrogen_tiles().is_some() {
            "nutrient tile"
        } else {
            "cell"
        };
        for (cell, pool) in &n.surface {
            println!(
                "  {support} {cell}: {} mg mineral N, {} mg residue N, {:.6} mol residue C",
                pool.mineral_mg_n, pool.residue_mg_n, pool.residue_mol_c
            );
            if let Some(soil) = &pool.active_topsoil {
                println!(
                    "    experimental active topsoil {:.6} mol C and {} mg organic N, cumulative soil respiration {:.6} mol C",
                    soil.active_mol_c, soil.organic_mg_n, soil.respired_mol_c
                );
                if let Some(t) = &soil.detritus {
                    println!(
                        "    detritus to topsoil {:.6} mol C and {} mg N, detritus respiration {:.6} mol C",
                        t.incorporated_mol_c, t.transferred_organic_mg_n, t.respired_mol_c
                    );
                }
            }
            if let Some(dead) = &pool.dead_tissues {
                println!(
                    "    dead wood {:.8} mol C, dead roots {:.8} mol C",
                    dead.wood_mol_c, dead.roots_mol_c
                );
            }
            if let Some(leaf) = &pool.leaf_litter {
                println!(
                    "    shed leaf C remaining {:.8} mol, processed C with unresolved fate {:.8} mol",
                    leaf.remaining_mol_c, leaf.unresolved_mol_c
                );
            }
        }
        for p in &s.plants {
            println!(
                "  plant {} ({:?}): {} mg tracked N",
                p.id.0, p.form, p.tracked_mg_n
            );
        }
    }
    for ((bottom, flux), stores) in run
        .layer_bottoms_m()
        .iter()
        .zip(&s.layer_fluxes)
        .zip(s.soil_m3.chunks(run.garden().grid().cells()?))
    {
        println!(
            "layer ending at {bottom:.3} m: stored {:.6} m³, downward {:.6} m³, uptake {:.6} m³",
            stores.iter().sum::<f64>(),
            flux.downward_m3,
            flux.uptake_m3
        );
    }
    for (id, population) in &s.fauna {
        println!(
            "animal population {id}: {:?} by patch, {} immigrants, {} emigrants, {} internal transfers, residual {}",
            population.in_patch,
            population.immigrated,
            population.emigrated,
            population.between_patch_transfers,
            population.residual()
        );
    }
    for outcome in &s.flower_outcomes {
        println!(
            "flower cohort {} at {}: {:?}, {} flowers, expected eventual fruits {}",
            outcome.cohort,
            outcome.at.0,
            outcome.status,
            outcome.flowers,
            outcome
                .expected_fruits
                .map_or_else(|| "unestimated".into(), |f| format!("{f:.2}"))
        );
    }
    for c in &s.seed_carriages {
        println!(
            "seed carriage {} · {} animals on route, {} seeds available, {} transported, {} exported",
            c.carriage, c.carriers, c.available_seeds, c.transferred, c.exported
        );
    }
    for r in &s.stem_removals {
        println!(
            "stem removal #{} · {} of {} stems · {} · {:.6} mol C · {} mg N",
            r.plant.0,
            r.removed,
            r.opening,
            r.fate.label(),
            r.moved_mol_c,
            r.moved_mg_n
        );
        if let Some(h) = &r.recovery {
            println!(
                "  exported wood {:.6} mol C, foliage {:.6} mol C, {} mg N; retained wood {:.6}, foliage {:.6}, roots {:.6}, reserve {:.6} mol C, {} mg N",
                h.exported_wood_mol_c,
                h.exported_leaf_mol_c,
                h.exported_mg_n,
                h.retained_wood_mol_c,
                h.retained_leaf_mol_c,
                h.retained_roots_mol_c,
                h.retained_reserve_mol_c,
                h.retained_mg_n
            );
        }
    }
    for c in &s.survival_censuses {
        for class in &c.classes {
            println!(
                "size class {}: {} of {} stems survived",
                class.class.0, class.surviving, class.opening
            );
        }
        println!(
            "survival census {}: {} eligible, {} died",
            c.census,
            c.eligible,
            c.died.len()
        );
    }
    for c in &s.seed_crops {
        if let Some(class) = c.source_class {
            println!("source class {} for maternal lot {}", class.0, c.lot);
        }
        if let Some(plant) = c.source_plant {
            println!("source plant {} for maternal lot {}", plant.0, c.lot);
        }
        println!(
            "maternal seed lot {}: {} realized, {:.6} mol C construction respiration",
            c.lot, c.realized, c.construction_respiration_mol_c
        );
    }
    for r in &s.recruitment {
        if let Some(c) = &r.counts {
            println!(
                "class {} from lot {} · {} opportunities, {} seeds tested, {} established, {} retained, {} to litter",
                r.seedling.0,
                r.lot,
                c.opportunities,
                c.tested,
                c.established,
                c.retained,
                c.to_litter
            );
            continue;
        }
        println!(
            "seed bank trial for plant {} from lot {}: {:?}",
            r.seedling.0, r.lot, r.outcome
        );
    }
    if s.seed_budget.produced > 0 || s.seed_budget.failed > 0 {
        println!(
            "{} seeds produced locally, {} failed to litter",
            s.seed_budget.produced, s.seed_budget.failed
        );
    }
    if s.seed_budget.sown > 0 || s.seed_budget.produced > 0 {
        let b = &s.seed_budget;
        println!(
            "seeds: {} sown, {} dispersed, {} established, {} collected, {} exported ({:.6} mol C), count residual {}",
            b.sown,
            b.dispersed,
            b.established,
            b.collected,
            b.exported,
            b.exported_mol_c,
            b.residual(&s.seed_lots)
        );
    }
    if let Some(export) = &s.seed_budget.to_inactive_land {
        println!(
            "{} seeds deposited on inactive land ({:.6} mol C, {} mg N)",
            export.count, export.mol_c, export.mg_n
        );
    }
    for (id, lot) in &s.seed_lots {
        println!(
            "seed lot {id} ({:?}): {} seeds in cell {}, {:.6} mol C",
            lot.form,
            lot.count,
            lot.cell.0,
            f64::from(lot.count) * lot.mol_c_per_seed
        );
    }
    for p in &s.plants {
        if let Some(class) = &p.cohort {
            println!(
                "class {} · {} stems of {} · reported stocks are totals",
                p.id.0, class.stems, class.taxon
            );
        }
        if let Some(profile) = run
            .leaf_profiles()
            .iter()
            .find(|profile| Some(profile.id) == p.leaf_profile)
        {
            println!(" {} {} · {}", p.id.0, profile.taxon, profile.source);
            if let Some(h) = &profile.hypothesis {
                println!(
                    "   User leaf hypothesis · {} · parent manifest {}",
                    h.trial.rationale, h.parent_manifest_sha256
                );
            }
        }
        if let Some(profile) = run
            .direct_leaf_profiles()
            .iter()
            .find(|profile| Some(profile.id) == p.leaf_profile)
        {
            println!(
                " {} {} · {:?} leaf coefficients · {}",
                p.id.0, profile.taxon, profile.basis, profile.source
            );
            if let Some(h) = &profile.hypothesis {
                println!(
                    "   User leaf hypothesis · {} · parent manifest {}",
                    h.trial.rationale, h.parent_manifest_sha256
                );
            }
        }
        if let Some(leaf) = &p.psii
            && let Some(fraction) = leaf.functional_fraction
        {
            println!(
                " {} functional PSII fraction {:.3}, leaf photon dose {:.3} mol m⁻²",
                p.id.0, fraction, leaf.photon_dose_mol_m2
            );
        }
        if let Some(o) = &p.organs {
            println!(
                " {} organs (mol C) leaf {:.6}, wood {:.6}, root {:.6}, reserve {:.6}, shed {:.6}, reserve spent on flush {:.6}, construction respiration {:.6}; foliated crown {:.6} m²",
                p.id.0,
                o.leaf_mol_c,
                o.wood_mol_c,
                o.root_mol_c,
                p.reserve_mol_c,
                o.shed_to_litter_mol_c,
                o.reserve_spent_on_flush_mol_c,
                o.construction_respiration_mol_c,
                o.foliated_crown_projection_m2
            );
        }
        if let Some(net) = p.daily_net_before_construction_mol_c {
            println!(
                "   Current allocation window: fixation less maintenance demand {net:+.6} mol C"
            );
        }
        if let Some(lot) = p.seed_lot {
            println!(
                "plant {} {} from seed lot {lot} at {}",
                p.id.0,
                if p.naturally_recruited {
                    "naturally recruited"
                } else {
                    "established"
                },
                p.planted_at.0
            );
            if let Some(parent) = p.seed_parent {
                use ecosim::living::SeedParent;
                match parent {
                    SeedParent::Individual(id) => println!("  maternal plant {}", id.0),
                    SeedParent::SizeClass(id) => println!("  maternal size class {}", id.0),
                }
            }
        }
        println!(
            "{:2} {:?}: {:.3} m tall, {:.4} mol structural C, {:.4} mol reserve C, {:.4} m³ unmet demand",
            p.id.0, p.form, p.height_m, p.structural_mol_c, p.reserve_mol_c, p.unmet_m3
        );
    }
    Ok(())
}

fn export_history(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let run = ecosim::living::Run::load(std::path::Path::new(path))?;
    run.export_history(std::io::BufWriter::new(std::io::stdout().lock()), || false)?;
    Ok(())
}

/// Plant sizes by form and the plot budgets after whole years (or days) of a scenario.
fn growth_summary(path: &str, years: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let (unit, label, years) = match years {
        [flag, rest @ ..] if flag == "--days" => (86400, "day", rest),
        all => (365 * 86400, "year", all),
    };
    let mut run = ecosim::living::Run::from_json(&read_scenario(path)?)?;
    let start = run.garden().start();
    let whole_units = (run.garden().end_exclusive().0 - start.0) / unit;
    let years: Vec<i64> = if years.is_empty() {
        (0..=whole_units).collect()
    } else {
        years.iter().map(|y| y.parse()).collect::<Result<_, _>>()?
    };
    let step = run.step_seconds();
    let mut rows = Vec::new();
    for year in years {
        let raw_at = start.0 + year * unit;
        let at = if run.garden().is_unbounded() {
            raw_at.max(start.0)
        } else {
            raw_at.clamp(start.0, run.garden().end_exclusive().0)
        };
        let state = run.seek(ecosim::Tick(at - (at - start.0) % step))?;
        let mut forms = std::collections::BTreeMap::<String, Vec<&ecosim::living::Plant>>::new();
        for p in &state.plants {
            forms.entry(format!("{:?}", p.form)).or_default().push(p);
        }
        let forms: serde_json::Map<String, serde_json::Value> = forms
            .into_iter()
            .map(|(form, plants)| {
                let n = plants.len() as f64;
                let mean = |f: fn(&ecosim::living::Plant) -> f64| {
                    plants.iter().map(|p| f(p)).sum::<f64>() / n
                };
                let tallest = plants.iter().map(|p| p.height_m).fold(0., f64::max);
                (
                    form,
                    serde_json::json!({
                        "plants": plants.len(),
                        "mean_height_m": mean(|p| p.height_m),
                        "tallest_m": tallest,
                        "mean_leaf_area_m2": mean(|p| p.leaf_area_m2),
                        "mean_structural_mol_c": mean(|p| p.structural_mol_c),
                        "mean_reserve_mol_c": mean(|p| p.reserve_mol_c),
                        "mean_water_received_m3": mean(|p| p.received_m3),
                        "mean_unmet_water_m3": mean(|p| p.unmet_m3),
                    }),
                )
            })
            .collect();
        let b = &state.budget;
        let mut row = serde_json::json!({
            label: year,
            "utc_s": state.at.0,
            "forms": forms,
            "rain_m3": b.rain_m3,
            "irrigation_m3": b.irrigation_m3,
            "transpiration_m3": b.transpiration_m3,
            "soil_evaporation_m3": b.soil_evaporation_m3,
            "drainage_m3": b.drainage_m3,
            "soil_water_m3": state.total_soil_water_m3(),
            "assimilation_mol_c": b.assimilation_mol_c,
            "respiration_mol_c": b.respiration_mol_c,
            "water_residual_m3": b.water_residual_m3,
            "carbon_residual_mol_c": b.carbon_residual_mol_c,
        });
        if let Some(wet) = &b.wet_weather {
            row["canopy_storage_m3"] = b.retained_rain_m3().into();
            row["canopy_evaporation_m3"] = wet.canopy_evaporation_m3.into();
            row["wet_surface_evaporation_m3"] = wet.wet_surface_evaporation_m3.into();
        }
        rows.push(row);
    }
    println!("{}", crate::report_json(&rows)?);
    Ok(())
}
fn read_scenario(path: impl AsRef<std::path::Path>) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    read_limited(path, ecosim::garden::MAX_SCENARIO_BYTES)
}
fn read_limited(
    path: impl AsRef<std::path::Path>,
    limit: usize,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let path = path.as_ref();
    let mut bytes = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(format!("{} exceeds {limit} bytes", path.display()).into());
    }
    Ok(bytes)
}
fn convergence(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    use ecosim::living::Run;
    let original = Run::from_json(bytes)?;
    let step = original.step_seconds();
    if step < 8 || step % 4 != 0 {
        return Err(
            "step_seconds must permit two exact integer halvings of at least two seconds".into(),
        );
    }
    let end = original.garden().end_exclusive();
    let mut doc: serde_json::Value = serde_json::from_slice(bytes)?;
    let mut rows = Vec::new();
    for seconds in [step, step / 2, step / 4] {
        doc["step_seconds"] = seconds.into();
        let mut run = Run::from_json(&serde_json::to_vec(&doc)?)?;
        let s = run.seek(end)?;
        rows.push((
            seconds,
            s.stored_carbon_mol(),
            s.total_soil_water_m3(),
            s.budget.water_residual_m3,
            s.budget.carbon_residual_mol_c,
            run.manifest_hash()?,
        ));
    }
    let (_, reference_c, reference_water, ..) = rows[2];
    println!(
        "Timestep sensitivity · stated times and computed balances · synthetic model · input SHA-256 {}\nFinal UTC second {}. Differences use the finest computed run.",
        original.input_hash(),
        end.0
    );
    println!(
        "step_s,stored_mol_c,soil_m3,delta_mol_c,delta_soil_m3,water_residual_m3,carbon_residual_mol_c,manifest_sha256"
    );
    for (seconds, c, water, wr, cr, hash) in rows {
        println!(
            "{seconds},{c:.8},{water:.8},{:.8},{:.8},{wr:.3e},{cr:.3e},{hash}",
            c - reference_c,
            water - reference_water
        );
    }
    Ok(())
}

fn write_forest_report(report: impl serde::Serialize) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    serde_json::to_writer_pretty(
        &mut out,
        &ecosim::claim::labelled(&report, ecosim::claim::ClaimClass::Stated)?,
    )?;
    writeln!(out)?;
    Ok(out.flush()?)
}

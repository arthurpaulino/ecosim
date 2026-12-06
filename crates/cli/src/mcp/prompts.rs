//! Reusable ecological planning & scientific analysis MCP Prompts.
use serde_json::{Value, json};

pub fn list_prompts() -> Value {
    json!({
        "prompts": [
            {
                "name": "reforestation-comparison",
                "description": "Design and compare multiple parallel reforestation treatments (e.g., pioneer-secondary mix vs monoculture vs assisted natural regeneration) with mass-balance & survival audits.",
                "arguments": [
                    { "name": "biome", "description": "Target biome (e.g., mata_atlantica, amazonia, cerrado, mediterranean)", "required": true },
                    { "name": "horizon_years", "description": "Simulation horizon in years (default: 5)", "required": false },
                    { "name": "boundary_path", "description": "Optional GIS parcel file (.kml, .kmz, .shp, .zip, .geojson)", "required": false }
                ]
            },
            {
                "name": "garden-planting-plan",
                "description": "Create a landscaped garden or courtyard planting plan with microclimate checks, sightlines, irrigation scheduling, and a Markdown planting schedule.",
                "arguments": [
                    { "name": "site_description", "description": "Goals, dimensions, sun exposure, and aesthetic or shade priorities", "required": true }
                ]
            },
            {
                "name": "soil-restoration-study",
                "description": "Run a controlled counterfactual study evaluating compost amendments, surface mulch, and irrigation on degraded soil across dry and wet seasons.",
                "arguments": [
                    { "name": "soil_texture", "description": "Starting texture (sand, sandy_loam, loam, clay)", "required": false }
                ]
            },
            {
                "name": "drought-stress-audit",
                "description": "Audit plant drought stress, root-zone water availability, conservation residuals, and epistemic ClaimClass provenance on the active project.",
                "arguments": []
            }
        ]
    })
}

pub fn get_prompt(name: &str, args: &Value) -> Result<Value, String> {
    let required_arg = |k: &str| -> Result<String, String> {
        args.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .ok_or_else(|| format!("missing required prompt argument `{k}`"))
    };
    let arg_str = |k: &str, default: &str| -> String {
        args.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(default)
            .to_string()
    };
    match name {
        "reforestation-comparison" => {
            let biome = required_arg("biome")?;
            let horizon = arg_str("horizon_years", "5");
            let boundary = arg_str("boundary_path", "(rectangular default grid)");
            Ok(json!({
                "description": "Parallel counterfactual reforestation experiment in EcoSim",
                "messages": [{
                    "role": "user",
                    "content": {
                        "type": "text",
                        "text": format!(
                            "Design and run a controlled reforestation comparison for biome `{biome}` over `{horizon}` years (boundary: {boundary}).\n\n\
                            Steps:\n\
                            1. Call `species_search` to choose native pioneer and late-secondary species suited to `{biome}`.\n\
                            2. Create or open the site with `project_create` (import boundary/DEM/EPW if provided).\n\
                            3. Keep `baseline` untreated as the control.\n\
                            4. Fork at least two parallel counterfactual branches (`branch_fork`), e.g. `mixed_nucleation` (nuclei planting + mulch + soil compost) and `row_monoculture` (single-species rows), applying interventions via `plant_add`, `apply_mulch`, `amend_soil`, and optional establishment `irrigate`.\n\
                            5. Run all branches forward in parallel with `branch_run_parallel`.\n\
                            6. Compare outcomes with `branch_compare` and verify `get_budgets` mass-conservation residuals (< 1e-6) and epistemic `ClaimClass` notes.\n\
                            7. Export a structured Markdown comparison report (`export_report`)."
                        )
                    }
                }]
            }))
        }
        "garden-planting-plan" => {
            let desc = required_arg("site_description")?;
            Ok(json!({
                "description": "Architectural landscape & garden planting plan workflow",
                "messages": [{
                    "role": "user",
                    "content": {
                        "type": "text",
                        "text": format!(
                            "Create a biophysically validated planting plan for: {desc}.\n\n\
                            Steps:\n\
                            1. Open or create the site (`project_open` or `project_create`) and place any buildings/walls (`place_building`).\n\
                            2. Use `probe_microclimate` and `climate_summary` to map sun/shade pockets and prevailing winds.\n\
                            3. Search `species_search` for sun-loving and shade-tolerant species matching those niches.\n\
                            4. Fork a design branch (`branch_fork`), add plants (`plant_add`), mulch (`apply_mulch`), soil compost (`amend_soil`), and recurring `irrigate` schedules.\n\
                            5. Advance 1–3 years (`sim_seek`), check views with `analyze_sightline`, and inspect water stress with `inspect_plants`.\n\
                            6. If EcoSim Studio is connected, capture a 3D view (`studio_capture_view`) and Top Plan ortho view (`studio_camera` preset `top_plan`).\n\
                            7. Generate the final Markdown planting plan & bill of materials via `export_report`."
                        )
                    }
                }]
            }))
        }
        "soil-restoration-study" => {
            let texture = arg_str("soil_texture", "sand");
            Ok(json!({
                "description": "Counterfactual soil organic matter, mulch, and water retention study",
                "messages": [{
                    "role": "user",
                    "content": {
                        "type": "text",
                        "text": format!(
                            "Evaluate soil restoration interventions starting from poor `{texture}` soil.\n\n\
                            Steps:\n\
                            1. Create a site with `soil_texture: \"{texture}\"` and `fertility: \"poor\"` via `project_create`.\n\
                            2. Fork three parallel branches: `control` (planted only), `compost_mulch` (`amend_soil` + `apply_mulch`), and `compost_mulch_irrigated` (+ establishment `irrigate`).\n\
                            3. Plant identical species cohorts on all branches (`plant_add`).\n\
                            4. Advance across dry and wet seasons with `branch_run_parallel`.\n\
                            5. Compare soil water retention (`inspect_soil`), carbon fixation (`branch_compare`), and water/carbon residuals (`get_budgets`)."
                        )
                    }
                }]
            }))
        }
        "drought-stress-audit" => Ok(json!({
            "description": "Hydrological drought stress & conservation audit on active workspace",
            "messages": [{
                "role": "user",
                "content": {
                    "type": "text",
                    "text": "Audit the active EcoSim simulation for drought stress and conservation integrity:\n\
                    1. Call `inspect_site`, `inspect_plants` (`stressed_only: true`), and `inspect_soil`.\n\
                    2. Call `get_budgets` to verify water and carbon conservation residuals and inspect `ClaimClass` provenance.\n\
                    3. Call `climate_summary` to identify dry periods and high-VPD intervals.\n\
                    4. Recommend concrete targeted interventions (e.g., mulch, compost amendment, crown thinning, or timed irrigation) and test them on a counterfactual fork."
                }
            }]
        })),
        _ => Err(format!("unknown prompt `{name}`")),
    }
}

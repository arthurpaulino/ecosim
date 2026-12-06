//! Complete MCP tool catalog (JSON Schemas + annotations) and execution dispatcher.
use super::scenario_builder::ProjectCreateSpec;
use super::studio_client::StudioClient;
use super::workspace::McpWorkspace;
use ecosim::Tick;
use ecosim::formats::{
    import_boundary_path, import_elevation_path, import_weather_path, rasterize_boundary,
};
use ecosim::garden::geometry::Prism;
use ecosim::geodesy::Wgs84Point;
use ecosim::living::{Action, Event};
use ecosim::uptake::PlantId;
use serde_json::{Value, json};
use std::path::Path;

fn tool_def(
    name: &str,
    description: &str,
    read_only: bool,
    destructive: bool,
    input_schema: Value,
) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
        "annotations": {
            "readOnlyHint": read_only,
            "destructiveHint": destructive,
            "idempotentHint": read_only,
            "openWorldHint": false
        }
    })
}

pub fn list_tools() -> Value {
    json!({
        "tools": [
            // --- Project & GIS / CAD / Weather Ingestion ---
            tool_def(
                "project_create",
                "Create a new site or cohort-landscape EcoSim project from parameters and/or imported GIS boundary (GeoJSON/KML/KMZ/Shapefile), DEM/contours (GeoTIFF/ASC/DXF/GeoJSON/SHP/CSV), and weather (EPW/CSV/JSON).",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Display name for the project" },
                        "scale": { "type": "string", "enum": ["site", "landscape"], "default": "site" },
                        "biome": { "type": "string", "enum": ["mata_atlantica", "amazonia", "cerrado", "temperate", "mediterranean"], "default": "mata_atlantica" },
                        "columns": { "type": "integer", "minimum": 2, "maximum": 120, "default": 12 },
                        "rows": { "type": "integer", "minimum": 2, "maximum": 120, "default": 12 },
                        "cell_m": { "type": "number", "minimum": 0.5, "maximum": 1000, "default": 4.0 },
                        "start_year": { "type": "integer", "default": 2025 },
                        "unbounded": { "type": "boolean", "default": true },
                        "soil_texture": { "type": "string", "enum": ["sand", "sandy_loam", "loam", "silt_loam", "clay_loam", "clay"], "default": "loam" },
                        "soil_depth_m": { "type": "number", "minimum": 0.3, "maximum": 4.0, "default": 1.2 },
                        "initial_wetness": { "type": "number", "minimum": 0.15, "maximum": 0.95, "default": 0.75 },
                        "fertility": { "type": "string", "enum": ["poor", "low", "medium", "rich"], "default": "medium" },
                        "topography": { "type": "string", "enum": ["flat", "slope", "valley", "ridge"], "default": "flat" },
                        "relief_m": { "type": "number", "minimum": 0.0, "default": 0.0 },
                        "latitude_deg": { "type": "number" },
                        "longitude_deg": { "type": "number" },
                        "boundary_path": { "type": "string", "description": "Path to GeoJSON, KML, KMZ, Shapefile (.shp/.zip), or CSV polygon" },
                        "elevation_path": { "type": "string", "description": "Path to GeoTIFF, Esri ASC, DXF/GeoJSON/SHP contours, or CSV DEM" },
                        "weather_path": { "type": "string", "description": "Path to EnergyPlus .epw, monthly CSV, or Forcing JSON" }
                    }
                })
            ),
            tool_def(
                "project_open",
                "Open a bundled EcoSim preset (meadow, courtyard, layered, mapped_forest, stand_classes, tilted_poplars, demo) or a scenario `.json` / `.archive` file from disk.",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "preset": { "type": "string", "description": "Bundled scenario preset name" },
                        "path": { "type": "string", "description": "Filesystem path to a .json scenario or .archive file" }
                    }
                })
            ),
            tool_def(
                "project_save",
                "Save the active (or specified) branch to an EcoSim `.archive` file or write the base scenario `.json`.",
                false, false,
                json!({
                    "type": "object",
                    "required": ["path"],
                    "properties": {
                        "path": { "type": "string", "description": "Output file path (.archive or .json)" },
                        "branch_id": { "type": "string" }
                    }
                })
            ),
            tool_def(
                "import_boundary",
                "Parse and rasterize a site boundary polygon from GeoJSON, KML, KMZ, Esri Shapefile (.shp/.zip with WGS 84 / SIRGAS 2000 / UTM), or CSV.",
                true, false,
                json!({
                    "type": "object",
                    "required": ["path"],
                    "properties": {
                        "path": { "type": "string" },
                        "cell_m": { "type": "number", "default": 10.0 },
                        "default_lat": { "type": "number", "default": -23.5505 },
                        "default_lon": { "type": "number", "default": -46.6333 }
                    }
                })
            ),
            tool_def(
                "import_elevation",
                "Parse and resample/interpolate terrain elevations from GeoTIFF (.tif/.tiff), Esri ASCII (.asc), DXF contours, GeoJSON contours, Shapefile contours, or CSV.",
                true, false,
                json!({
                    "type": "object",
                    "required": ["path"],
                    "properties": {
                        "path": { "type": "string" },
                        "target_cols": { "type": "integer", "default": 12 },
                        "target_rows": { "type": "integer", "default": 12 },
                        "width_m": { "type": "number", "default": 10.0 },
                        "origin_lat": { "type": "number", "default": -23.5505 },
                        "origin_lon": { "type": "number", "default": -46.6333 }
                    }
                })
            ),
            tool_def(
                "import_weather",
                "Parse an EnergyPlus Weather (.epw), monthly climate CSV, or EcoSim Forcing JSON file into a 12-month climate summary and hourly forcing statistics.",
                true, false,
                json!({
                    "type": "object",
                    "required": ["path"],
                    "properties": {
                        "path": { "type": "string" }
                    }
                })
            ),
            tool_def(
                "species_search",
                "Search EcoSim's empirically sourced species trait library by taxon/common name, plant form, flagship, or region/biome keyword.",
                true, false,
                json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Substring match across id, taxon, common name, biome, or notes" },
                        "form": { "type": "string", "enum": ["tree", "shrub", "palm", "grass", "bean", "sunflower", "sensitive"] },
                        "flagship": { "type": "string", "enum": ["courtyard", "district", "landscape"] },
                        "limit": { "type": "integer", "default": 25 }
                    }
                })
            ),
            tool_def(
                "species_get",
                "Retrieve the complete empirical trait record, citations, evidence tiers, and uncertainty bounds for one species ID.",
                true, false,
                json!({
                    "type": "object",
                    "required": ["species_id"],
                    "properties": {
                        "species_id": { "type": "string" }
                    }
                })
            ),

            // --- Simulation Time & Parallel Branching ---
            tool_def(
                "sim_seek",
                "Advance or rewind the active (or specified) branch to an absolute UTC timestamp or relative delta (`delta_hours`, `delta_days`, `delta_years`).",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "branch_id": { "type": "string" },
                        "at_utc": { "type": "integer" },
                        "delta_hours": { "type": "number" },
                        "delta_days": { "type": "number" },
                        "delta_years": { "type": "number" }
                    }
                })
            ),
            tool_def(
                "branch_list",
                "List all branches in the parallel scenario DAG with parent links, fork ticks, tips, paused state, and comparative KPIs.",
                true, false,
                json!({ "type": "object", "properties": {} })
            ),
            tool_def(
                "branch_fork",
                "Fork a named counterfactual branch from a source branch at `at_utc` (defaults to current timestamp) with zero mutation to the parent.",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "source_id": { "type": "string", "description": "Parent branch ID (defaults to active branch)" },
                        "at_utc": { "type": "integer" },
                        "name": { "type": "string", "description": "Human-readable name for the scenario branch" },
                        "activate": { "type": "boolean", "default": true }
                    }
                })
            ),
            tool_def(
                "branch_switch",
                "Switch the active branch (optionally seeking to `at_utc`).",
                false, false,
                json!({
                    "type": "object",
                    "required": ["branch_id"],
                    "properties": {
                        "branch_id": { "type": "string" },
                        "at_utc": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "branch_pause",
                "Pause or resume a branch (or `\"__all__\"`) during parallel execution.",
                false, false,
                json!({
                    "type": "object",
                    "required": ["branch_id", "paused"],
                    "properties": {
                        "branch_id": { "type": "string" },
                        "paused": { "type": "boolean" }
                    }
                })
            ),
            tool_def(
                "branch_rename",
                "Rename a non-baseline scenario branch.",
                false, false,
                json!({
                    "type": "object",
                    "required": ["branch_id", "name"],
                    "properties": {
                        "branch_id": { "type": "string" },
                        "name": { "type": "string" }
                    }
                })
            ),
            tool_def(
                "branch_delete",
                "Delete a non-baseline branch (optionally removing all descendant branches via `delete_subtree`).",
                false, true,
                json!({
                    "type": "object",
                    "required": ["branch_id"],
                    "properties": {
                        "branch_id": { "type": "string" },
                        "delete_subtree": { "type": "boolean", "default": false }
                    }
                })
            ),
            tool_def(
                "branch_run_parallel",
                "Advance all unpaused branches in parallel across CPU threads to a target timestamp or relative delta.",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "at_utc": { "type": "integer" },
                        "delta_hours": { "type": "number" },
                        "delta_days": { "type": "number" },
                        "delta_years": { "type": "number" }
                    }
                })
            ),
            tool_def(
                "branch_compare",
                "Compute a deterministic biophysical diff between two branches (defaults to baseline vs active branch) at `at_utc`.",
                true, false,
                json!({
                    "type": "object",
                    "properties": {
                        "reference_id": { "type": "string", "default": "baseline" },
                        "managed_id": { "type": "string" },
                        "at_utc": { "type": "integer" }
                    }
                })
            ),

            // --- Ecological & Landscape Interventions ---
            tool_def(
                "plant_add",
                "Transplant one or more specimens from the species library (`mode`: `single`, `rows`, `grid`, or `nuclei`). Auto-forks when targeting Baseline.",
                false, false,
                json!({
                    "type": "object",
                    "required": ["species_id"],
                    "properties": {
                        "species_id": { "type": "string" },
                        "mode": { "type": "string", "enum": ["single", "rows", "grid", "nuclei"], "default": "single" },
                        "east_m": { "type": "number", "description": "Single plant East coordinate (m)" },
                        "north_m": { "type": "number", "description": "Single plant North coordinate (m)" },
                        "positions": {
                            "type": "array",
                            "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                            "description": "Explicit list of [east_m, north_m] positions"
                        },
                        "west_m": { "type": "number" },
                        "east_max_m": { "type": "number" },
                        "south_m": { "type": "number" },
                        "north_max_m": { "type": "number" },
                        "row_spacing_m": { "type": "number", "default": 4.0 },
                        "col_spacing_m": { "type": "number", "default": 3.0 },
                        "height_m": { "type": "number" },
                        "root_zone": { "type": "integer", "minimum": 0, "description": "Optional root zone ID for physical-soil scenarios" },
                        "tag": { "type": "string" },
                        "branch_id": { "type": "string" },
                        "branch_name": { "type": "string" },
                        "at_utc": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "sow_seeds",
                "Sow seeds at a point (`east_m`, `north_m`) on the active or specified branch.",
                false, false,
                json!({
                    "type": "object",
                    "required": ["form", "east_m", "north_m"],
                    "properties": {
                        "form": { "type": "string", "enum": ["tree", "shrub", "palm", "grass", "bean", "sunflower", "sensitive"] },
                        "taxon": { "type": "string" },
                        "east_m": { "type": "number" },
                        "north_m": { "type": "number" },
                        "count": { "type": "integer", "minimum": 1, "default": 25 },
                        "mol_c_per_seed": { "type": "number", "default": 0.001 },
                        "branch_id": { "type": "string" },
                        "branch_name": { "type": "string" },
                        "at_utc": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "irrigate",
                "Schedule single or recurring irrigation at a cell, point (`east_m`, `north_m`), or irrigation `area_id`.",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "cell": { "type": "integer" },
                        "east_m": { "type": "number" },
                        "north_m": { "type": "number" },
                        "area_id": { "type": "integer" },
                        "volume_l": { "type": "number", "description": "Volume per application in litres" },
                        "volume_m3": { "type": "number", "description": "Volume per application in cubic metres" },
                        "applications": { "type": "integer", "minimum": 1, "default": 1 },
                        "interval_hours": { "type": "number", "default": 24.0 },
                        "branch_id": { "type": "string" },
                        "branch_name": { "type": "string" },
                        "at_utc": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "amend_soil",
                "Incorporate organic compost/humus into topsoil cells (increases organic C, organic N, and dynamic water retention).",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "cells": { "type": "array", "items": { "type": "integer" } },
                        "east_m": { "type": "number" },
                        "north_m": { "type": "number" },
                        "radius_m": { "type": "number", "default": 2.5 },
                        "all_cells": { "type": "boolean" },
                        "organic_mol_c_per_m2": { "type": "number", "default": 120.0 },
                        "organic_mg_n_per_m2": { "type": "integer", "default": 2400 },
                        "branch_id": { "type": "string" },
                        "branch_name": { "type": "string" },
                        "at_utc": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "apply_mulch",
                "Apply decaying organic surface mulch to target cells (reduces soil evaporation and buffers emergence).",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "cells": { "type": "array", "items": { "type": "integer" } },
                        "east_m": { "type": "number" },
                        "north_m": { "type": "number" },
                        "radius_m": { "type": "number", "default": 2.5 },
                        "all_cells": { "type": "boolean" },
                        "mol_c_per_m2": { "type": "number", "default": 95.0 },
                        "branch_id": { "type": "string" },
                        "branch_name": { "type": "string" },
                        "at_utc": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "mow_ground",
                "Mow or weed clonal herbaceous groundcover and grasses to `target_height_cm`.",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "cells": { "type": "array", "items": { "type": "integer" } },
                        "east_m": { "type": "number" },
                        "north_m": { "type": "number" },
                        "radius_m": { "type": "number", "default": 2.5 },
                        "all_cells": { "type": "boolean" },
                        "target_height_cm": { "type": "number", "default": 5.0 },
                        "remove_clippings": { "type": "boolean", "default": false },
                        "branch_id": { "type": "string" },
                        "branch_name": { "type": "string" },
                        "at_utc": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "prune_plant",
                "Prune foliage by `fraction` OR shape crown geometry (`clearance_m`, `max_height_m`, directional `north_m`/`east_m`/`south_m`/`west_m`).",
                false, false,
                json!({
                    "type": "object",
                    "required": ["plant_id"],
                    "properties": {
                        "plant_id": { "type": "integer" },
                        "fraction": { "type": "number", "minimum": 0.01, "maximum": 0.99 },
                        "clearance_m": { "type": "number" },
                        "max_height_m": { "type": "number" },
                        "north_m": { "type": "number" },
                        "east_m": { "type": "number" },
                        "south_m": { "type": "number" },
                        "west_m": { "type": "number" },
                        "branch_id": { "type": "string" },
                        "branch_name": { "type": "string" },
                        "at_utc": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "thin_stems",
                "Thin a number of stems from a multi-stem stand/plant or remove a plant completely (`remove_entire: true`).",
                false, true,
                json!({
                    "type": "object",
                    "required": ["plant_id"],
                    "properties": {
                        "plant_id": { "type": "integer" },
                        "stems": { "type": "integer", "minimum": 1, "default": 1 },
                        "fate": { "type": "string", "enum": ["remove_off_site", "leave_on_site"], "default": "remove_off_site" },
                        "remove_entire": { "type": "boolean", "default": false },
                        "branch_id": { "type": "string" },
                        "branch_name": { "type": "string" },
                        "at_utc": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "place_building",
                "Place an impermeable 3D prism building or wall that casts shadows and routes roof rain.",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "footprint_en_m": {
                            "type": "array",
                            "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }
                        },
                        "west_m": { "type": "number" },
                        "east_m": { "type": "number" },
                        "south_m": { "type": "number" },
                        "north_m": { "type": "number" },
                        "base_up_m": { "type": "number", "default": 0.0 },
                        "top_up_m": { "type": "number", "default": 4.0 },
                        "branch_id": { "type": "string" },
                        "branch_name": { "type": "string" },
                        "at_utc": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "landscape_manage",
                "Apply a mid-run silvicultural or disturbance intervention (`selective_thin`, `enrich_plant`, `cut_firebreak`, `prescribed_burn`) on cohort landscape cells.",
                false, false,
                json!({
                    "type": "object",
                    "required": ["kind"],
                    "properties": {
                        "kind": { "type": "string", "enum": ["selective_thin", "enrich_plant", "cut_firebreak", "prescribed_burn"] },
                        "cells": { "type": "array", "items": { "type": "integer" } },
                        "all_cells": { "type": "boolean" },
                        "removal_fraction": { "type": "number" },
                        "wood_export_fraction": { "type": "number" },
                        "species_index": { "type": "integer" },
                        "stems_per_cell": { "type": "integer" },
                        "age_years": { "type": "integer" },
                        "severity": { "type": "integer", "minimum": 1, "maximum": 3 },
                        "branch_id": { "type": "string" },
                        "branch_name": { "type": "string" },
                        "at_utc": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "event_cancel",
                "Cancel a previously scheduled management event (`at_utc`, `sequence`) on a non-baseline branch.",
                false, true,
                json!({
                    "type": "object",
                    "required": ["at_utc", "sequence"],
                    "properties": {
                        "branch_id": { "type": "string" },
                        "at_utc": { "type": "integer" },
                        "sequence": { "type": "integer" }
                    }
                })
            ),

            // --- Inspection, Scientific Diagnostics & Export ---
            tool_def(
                "inspect_site",
                "Return the full snapshot of the active project, time, grid, plant totals, soil water, landscape cohorts, active models, and conservation residuals.",
                true, false,
                json!({ "type": "object", "properties": {} })
            ),
            tool_def(
                "inspect_plants",
                "Inspect individual plants with optional filters (`taxon`, `form`, `stressed_only`, `plant_id`, `limit`).",
                true, false,
                json!({
                    "type": "object",
                    "properties": {
                        "branch_id": { "type": "string" },
                        "taxon": { "type": "string" },
                        "form": { "type": "string" },
                        "stressed_only": { "type": "boolean", "default": false },
                        "plant_id": { "type": "integer" },
                        "limit": { "type": "integer", "default": 50 }
                    }
                })
            ),
            tool_def(
                "inspect_soil",
                "Inspect soil profile layers, capacity, active topsoil C/N, effective retention, and optional depth-window point sampling.",
                true, false,
                json!({
                    "type": "object",
                    "properties": {
                        "branch_id": { "type": "string" },
                        "east_m": { "type": "number" },
                        "north_m": { "type": "number" },
                        "top_m": { "type": "number", "default": 0.0 },
                        "bottom_m": { "type": "number", "default": 0.30 }
                    }
                })
            ),
            tool_def(
                "get_budgets",
                "Return exact water and carbon mass-conservation budgets, residuals, optional interval balance, and epistemic ClaimClass labels.",
                true, false,
                json!({
                    "type": "object",
                    "properties": {
                        "branch_id": { "type": "string" },
                        "start_utc": { "type": "integer" },
                        "end_utc": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "analyze_sightline",
                "Evaluate 3D optical visibility and crown/building occluders from an observer point to a target rectangle.",
                true, false,
                json!({
                    "type": "object",
                    "required": ["observer_enu_m", "target_center_enu_m"],
                    "properties": {
                        "branch_id": { "type": "string" },
                        "observer_enu_m": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                        "target_center_enu_m": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                        "target_width_m": { "type": "number", "default": 2.0 },
                        "target_height_m": { "type": "number", "default": 2.0 },
                        "extinction_k": { "type": "number", "default": 0.5 }
                    }
                })
            ),
            tool_def(
                "probe_microclimate",
                "Compute sky-view factor and vertical crown light profile (0, 1.5, 3.0, 6.0 m) at an `(east_m, north_m, height_m)` point.",
                true, false,
                json!({
                    "type": "object",
                    "required": ["east_m", "north_m"],
                    "properties": {
                        "branch_id": { "type": "string" },
                        "east_m": { "type": "number" },
                        "north_m": { "type": "number" },
                        "height_m": { "type": "number", "default": 1.5 }
                    }
                })
            ),
            tool_def(
                "climate_summary",
                "Compute the site wind rose and binned weather forcing timeline over the active scenario's climatology.",
                true, false,
                json!({ "type": "object", "properties": {} })
            ),
            tool_def(
                "export_csv",
                "Export the branch simulation time-series history as CSV (returned directly or saved to `out_path`).",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "branch_id": { "type": "string" },
                        "out_path": { "type": "string" }
                    }
                })
            ),
            tool_def(
                "export_report",
                "Generate a Markdown ecological & planting-plan BOM report (returned directly or saved to `out_path`).",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "out_path": { "type": "string" }
                    }
                })
            ),
            tool_def(
                "run_validation",
                "Run EcoSim's empirical validation suite (`scoreboard`, `bio-accuracy`, or `all`) and return structured benchmark metrics.",
                true, false,
                json!({
                    "type": "object",
                    "properties": {
                        "suite": { "type": "string", "enum": ["scoreboard", "bio-accuracy", "all"], "default": "scoreboard" }
                    }
                })
            ),

            // --- Opt-In Live Desktop Studio Bridge ---
            tool_def(
                "studio_connect",
                "Connect to a running EcoSim Desktop Studio with its opt-in Agent Bridge enabled. Optional `mirror_mode` syncs workspace changes live to the 3D Studio.",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "session_file": { "type": "string", "description": "Optional explicit path to mcp-session.json" },
                        "mirror_mode": { "type": "boolean", "default": true }
                    }
                })
            ),
            tool_def(
                "studio_status",
                "Inspect the live EcoSim Desktop Studio session (active project, time, branch, camera, overlay, selection, viewport size).",
                true, false,
                json!({ "type": "object", "properties": {} })
            ),
            tool_def(
                "studio_camera",
                "Drive EcoSim Studio's live 3D Orbit camera (pivot, distance, yaw/pitch, perspective/orthographic projection, 8-direction presets, Top Plan, or frame plant/site).",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "preset": { "type": "string", "enum": ["top_plan", "north", "south", "east", "west", "ne", "nw", "se", "sw", "frame_site"] },
                        "projection": { "type": "string", "enum": ["perspective", "orthographic"] },
                        "pivot_east_m": { "type": "number" },
                        "pivot_north_m": { "type": "number" },
                        "distance_m": { "type": "number" },
                        "yaw_deg": { "type": "number" },
                        "pitch_deg": { "type": "number" },
                        "frame_plant_id": { "type": "integer" }
                    }
                })
            ),
            tool_def(
                "studio_overlay",
                "Switch the active 3D heatmap overlay in EcoSim Studio (`natural`, `water`, `sunlight`, `nitrogen`, `soil_quality`, `under_canopy`, `residue_n`, `seeds`, `biomass`, `fuel`, `stand_age`).",
                false, false,
                json!({
                    "type": "object",
                    "required": ["mode"],
                    "properties": {
                        "mode": { "type": "string" }
                    }
                })
            ),
            tool_def(
                "studio_select",
                "Select a plant (`plant_id`) or ground cell (`cell` or `east_m`/`north_m`) in EcoSim Studio's live 3D viewport.",
                false, false,
                json!({
                    "type": "object",
                    "properties": {
                        "plant_id": { "type": "integer" },
                        "cell": { "type": "integer" },
                        "east_m": { "type": "number" },
                        "north_m": { "type": "number" }
                    }
                })
            ),
            tool_def(
                "studio_capture_view",
                "Capture the live 3D viewport of EcoSim Desktop Studio as a PNG image (returned as MCP ImageContent for multimodal inspection).",
                true, false,
                json!({ "type": "object", "properties": {} })
            ),
        ]
    })
}

pub fn call_tool(ws: &mut McpWorkspace, name: &str, args: &Value) -> Result<Value, String> {
    let emit_structured = ws.protocol_version == "2025-06-18";
    match dispatch_tool(ws, name, args) {
        Ok(ToolOutput::Json(val)) => {
            let text = serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string());
            let mut out = json!({
                "content": [{ "type": "text", "text": text }],
                "isError": false
            });
            if emit_structured {
                out["structuredContent"] = val;
            }
            Ok(out)
        }
        Ok(ToolOutput::Image {
            base64_png,
            caption,
            meta,
        }) => {
            let mut out = json!({
                "content": [
                    { "type": "text", "text": caption },
                    { "type": "image", "data": base64_png, "mimeType": "image/png" }
                ],
                "isError": false
            });
            if emit_structured {
                out["structuredContent"] = meta;
            }
            Ok(out)
        }
        Err(DispatchError::UnknownTool(tool)) => Err(format!("unknown tool `{tool}`")),
        Err(DispatchError::Execution(msg)) => Ok(json!({
            "content": [{ "type": "text", "text": format!("Error: {msg}") }],
            "isError": true
        })),
    }
}

enum DispatchError {
    UnknownTool(String),
    Execution(String),
}

impl From<String> for DispatchError {
    fn from(s: String) -> Self {
        Self::Execution(s)
    }
}

impl From<&str> for DispatchError {
    fn from(s: &str) -> Self {
        Self::Execution(s.to_string())
    }
}

enum ToolOutput {
    Json(Value),
    Image {
        base64_png: String,
        caption: String,
        meta: Value,
    },
}

fn fold_search_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch.to_ascii_lowercase() {
            '_' | '-' => out.push(' '),
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => out.push('e'),
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => out.push('i'),
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => out.push('o'),
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => out.push('u'),
            'ç' | 'Ç' => out.push('c'),
            'ñ' | 'Ñ' => out.push('n'),
            other => out.push(other),
        }
    }
    out
}

fn dispatch_tool(
    ws: &mut McpWorkspace,
    name: &str,
    args: &Value,
) -> Result<ToolOutput, DispatchError> {
    let s = |k: &str| args.get(k).and_then(Value::as_str);
    let f = |k: &str| args.get(k).and_then(Value::as_f64);
    let i = |k: &str| args.get(k).and_then(Value::as_i64);
    let u = |k: &str| args.get(k).and_then(Value::as_u64);
    let b = |k: &str| args.get(k).and_then(Value::as_bool);

    match name {
        "project_create" => {
            let spec = ProjectCreateSpec {
                name: s("name").unwrap_or("EcoSim Project").to_string(),
                scale: s("scale").unwrap_or("site").to_string(),
                biome: s("biome").unwrap_or("mata_atlantica").to_string(),
                columns: u("columns").unwrap_or(12) as usize,
                rows: u("rows").unwrap_or(12) as usize,
                cell_m: f("cell_m").unwrap_or(4.0),
                start_year: i("start_year").unwrap_or(2025) as i32,
                unbounded: b("unbounded").unwrap_or(true),
                soil_texture: s("soil_texture").unwrap_or("loam").to_string(),
                soil_depth_m: f("soil_depth_m").unwrap_or(1.2),
                initial_wetness: f("initial_wetness").unwrap_or(0.75),
                fertility: s("fertility").unwrap_or("medium").to_string(),
                topography: s("topography").unwrap_or("flat").to_string(),
                relief_m: f("relief_m").unwrap_or(0.0),
                boundary_path: s("boundary_path").map(ToString::to_string),
                elevation_path: s("elevation_path").map(ToString::to_string),
                weather_path: s("weather_path").map(ToString::to_string),
                latitude_deg: f("latitude_deg"),
                longitude_deg: f("longitude_deg"),
            };
            Ok(ToolOutput::Json(ws.create_project(&spec)?))
        }
        "project_open" => {
            if let Some(p) = s("path") {
                Ok(ToolOutput::Json(ws.open_path(Path::new(p))?))
            } else if let Some(preset) = s("preset") {
                Ok(ToolOutput::Json(ws.open_preset(preset)?))
            } else {
                Err("specify either `preset` or `path`".into())
            }
        }
        "project_save" => {
            let p = s("path").ok_or("missing `path`")?;
            Ok(ToolOutput::Json(
                ws.save_project(Path::new(p), s("branch_id"))?,
            ))
        }
        "import_boundary" => {
            let p = s("path").ok_or("missing `path`")?;
            let origin = Wgs84Point {
                latitude_deg: f("default_lat").unwrap_or(-23.5505),
                longitude_deg: f("default_lon").unwrap_or(-46.6333),
            };
            let boundary = import_boundary_path(Path::new(p), origin).map_err(|e| e.to_string())?;
            let cell_m = f("cell_m").unwrap_or(10.0);
            let rasterized = rasterize_boundary(&boundary, cell_m).map_err(|e| e.to_string())?;
            Ok(ToolOutput::Json(json!({
                "boundary": boundary,
                "rasterized": rasterized,
            })))
        }
        "import_elevation" => {
            let p = s("path").ok_or("missing `path`")?;
            let origin = Wgs84Point {
                latitude_deg: f("origin_lat").unwrap_or(-23.5505),
                longitude_deg: f("origin_lon").unwrap_or(-46.6333),
            };
            let grid = import_elevation_path(
                Path::new(p),
                u("target_cols").unwrap_or(12) as usize,
                u("target_rows").unwrap_or(12) as usize,
                f("width_m").unwrap_or(10.0),
                origin,
            )
            .map_err(|e| e.to_string())?;
            Ok(ToolOutput::Json(
                serde_json::to_value(&grid).map_err(|e| e.to_string())?,
            ))
        }
        "import_weather" => {
            let p = s("path").ok_or("missing `path`")?;
            let w = import_weather_path(Path::new(p)).map_err(|e| e.to_string())?;
            Ok(ToolOutput::Json(json!({
                "format": w.format,
                "station_name": w.station_name,
                "site": w.site,
                "elevation_m": w.elevation_m,
                "timezone_offset_h": w.timezone_offset_h,
                "hourly_interval_count": w.forcing_intervals.len(),
                "months": w.months,
                "summary": w.summary,
                "source_sha256": w.source_sha256,
            })))
        }
        "species_search" => {
            let lib =
                ecosim::species_library::SpeciesLibrary::bundled().map_err(|e| e.to_string())?;
            let q = s("query").map(str::to_ascii_lowercase);
            let form_f = s("form").map(str::to_ascii_lowercase);
            let flag_f = match s("flagship") {
                Some(fl) => {
                    Some(ecosim::species_library::Flagship::parse(fl).map_err(|e| e.to_string())?)
                }
                None => None,
            };
            let limit = u("limit").unwrap_or(25) as usize;
            let mut hits = Vec::new();
            for rec in &lib.entries {
                if let Some(fl) = flag_f
                    && !rec.flagships.contains(&fl)
                {
                    continue;
                }
                if let Some(ff) = &form_f
                    && format!("{:?}", rec.form).to_ascii_lowercase() != *ff
                {
                    continue;
                }
                if let Some(qs) = &q {
                    let needle = fold_search_text(qs);
                    let mut hay = format!(
                        "{} {} {} {:?} {}",
                        rec.id, rec.taxon, rec.common_name, rec.flagships, rec.growth_pace_status
                    );
                    if let Some(tpl) = &rec.biology_template {
                        hay.push(' ');
                        hay.push_str(&tpl.provenance);
                    }
                    for param in rec.parameters.values() {
                        hay.push(' ');
                        hay.push_str(&param.source);
                        if let Some(note) = &param.note {
                            hay.push(' ');
                            hay.push_str(note);
                        }
                    }
                    if !fold_search_text(&hay).contains(&needle) {
                        continue;
                    }
                }
                let rule = rec.allometric_rule();
                hits.push(json!({
                    "id": rec.id,
                    "taxon": rec.taxon,
                    "common_name": rec.common_name,
                    "form": format!("{:?}", rec.form),
                    "flagships": rec.flagships,
                    "growth_pace_status": rec.growth_pace_status,
                    "max_height_m": rule.max_height_m,
                    "parameters_count": rec.parameters.len(),
                }));
                if hits.len() >= limit {
                    break;
                }
            }
            Ok(ToolOutput::Json(json!({
                "total_in_library": lib.entries.len(),
                "matched": hits.len(),
                "species": hits,
            })))
        }
        "species_get" => {
            let id = s("species_id").ok_or("missing `species_id`")?;
            let lib =
                ecosim::species_library::SpeciesLibrary::bundled().map_err(|e| e.to_string())?;
            let rec = lib
                .get(id)
                .ok_or_else(|| format!("unknown species_id `{id}`"))?;
            Ok(ToolOutput::Json(
                serde_json::to_value(rec).map_err(|e| e.to_string())?,
            ))
        }

        // --- Time & Branching ---
        "sim_seek" => Ok(ToolOutput::Json(ws.sim_seek(
            s("branch_id"),
            i("at_utc"),
            f("delta_hours"),
            f("delta_days"),
            f("delta_years"),
        )?)),
        "branch_list" => Ok(ToolOutput::Json(ws.branch_list_json())),
        "branch_fork" => Ok(ToolOutput::Json(ws.branch_fork(
            s("source_id"),
            i("at_utc"),
            s("name"),
            b("activate").unwrap_or(true),
        )?)),
        "branch_switch" => {
            let bid = s("branch_id").ok_or("missing `branch_id`")?;
            Ok(ToolOutput::Json(ws.branch_switch(bid, i("at_utc"))?))
        }
        "branch_pause" => {
            let bid = s("branch_id").ok_or("missing `branch_id`")?;
            let paused = b("paused").ok_or("missing `paused`")?;
            Ok(ToolOutput::Json(ws.branch_pause(bid, paused)?))
        }
        "branch_rename" => {
            let bid = s("branch_id").ok_or("missing `branch_id`")?;
            let new_name = s("name").ok_or("missing `name`")?;
            Ok(ToolOutput::Json(ws.branch_rename(bid, new_name)?))
        }
        "branch_delete" => {
            let bid = s("branch_id").ok_or("missing `branch_id`")?;
            Ok(ToolOutput::Json(ws.branch_delete(
                bid,
                b("delete_subtree").unwrap_or(false),
            )?))
        }
        "branch_run_parallel" => Ok(ToolOutput::Json(ws.branch_run_parallel(
            i("at_utc"),
            f("delta_hours"),
            f("delta_days"),
            f("delta_years"),
        )?)),
        "branch_compare" => Ok(ToolOutput::Json(ws.branch_compare(
            s("reference_id"),
            s("managed_id"),
            i("at_utc"),
        )?)),

        // --- Interventions ---
        "plant_add" => {
            let species_id = s("species_id").ok_or("missing `species_id`")?;
            let positions = compute_plant_positions(ws, args)?;
            Ok(ToolOutput::Json(ws.plant_add(
                species_id,
                positions,
                f("height_m"),
                u("root_zone").map(|v| v as u32),
                s("tag"),
                s("branch_id"),
                s("branch_name"),
                i("at_utc"),
            )?))
        }
        "sow_seeds" => {
            let form = McpWorkspace::parse_form(s("form").ok_or("missing `form`")?)?;
            let east_m = f("east_m").ok_or("missing `east_m`")?;
            let north_m = f("north_m").ok_or("missing `north_m`")?;
            let count = u("count").unwrap_or(25).max(1) as u32;
            let mol_c = f("mol_c_per_seed").unwrap_or(0.001).max(1e-6);
            let taxon = s("taxon").map(ToString::to_string);
            Ok(ToolOutput::Json(ws.apply_actions(
                s("branch_id"),
                s("branch_name"),
                i("at_utc"),
                |run, event_at, seq| {
                    let lot = run.next_seed_lot_id().map_err(|e| e.to_string())?;
                    Ok(vec![Event {
                        at: event_at,
                        sequence: seq,
                        action: Action::Sow {
                            taxon,
                            leaf_profile: None,
                            lot,
                            form,
                            east_m,
                            north_m,
                            count,
                            mol_c_per_seed: mol_c,
                        },
                    }])
                },
            )?))
        }
        "irrigate" => {
            let volume_m3 = match (f("volume_m3"), f("volume_l")) {
                (Some(m3), _) => m3,
                (None, Some(l)) => l / 1000.0,
                (None, None) => return Err("specify `volume_l` or `volume_m3`".into()),
            };
            if !volume_m3.is_finite() || volume_m3 <= 0.0 {
                return Err("irrigation volume must be positive".into());
            }
            let apps = u("applications").unwrap_or(1).clamp(1, 365) as usize;
            let raw_interval_s = (f("interval_hours").unwrap_or(24.0) * 3600.0)
                .round()
                .max(1.0) as i64;
            let area_id = u("area_id").map(|v| v as u32);
            Ok(ToolOutput::Json(ws.apply_actions(
                s("branch_id"),
                s("branch_name"),
                i("at_utc"),
                |run, event_at, seq| {
                    let step = run.step_seconds().max(1);
                    let interval_s = ((raw_interval_s + step / 2) / step).max(1) * step;
                    let mut events = Vec::with_capacity(apps);
                    let cell = if area_id.is_none() {
                        Some(McpWorkspace::resolve_cell_single(run, args)?)
                    } else {
                        None
                    };
                    for k in 0..apps {
                        let at = Tick(event_at.0 + k as i64 * interval_s);
                        if !run.garden().covers(at) {
                            break;
                        }
                        let action = if let Some(area) = area_id {
                            Action::IrrigateArea { area, volume_m3 }
                        } else {
                            Action::Irrigate {
                                cell: cell.unwrap(),
                                volume_m3,
                            }
                        };
                        events.push(Event {
                            at,
                            sequence: seq + k as u32,
                            action,
                        });
                    }
                    Ok(events)
                },
            )?))
        }
        "amend_soil" => {
            let org_c = f("organic_mol_c_per_m2").unwrap_or(120.0);
            let org_n = u("organic_mg_n_per_m2").unwrap_or(2400) as u32;
            Ok(ToolOutput::Json(ws.apply_actions(
                s("branch_id"),
                s("branch_name"),
                i("at_utc"),
                |run, event_at, seq| {
                    let cells = McpWorkspace::resolve_cells_arg(run, args)?;
                    Ok(vec![Event {
                        at: event_at,
                        sequence: seq,
                        action: Action::AmendSoil {
                            cells,
                            organic_mol_c_per_m2: org_c,
                            organic_mg_n_per_m2: org_n,
                        },
                    }])
                },
            )?))
        }
        "apply_mulch" => {
            let mol_c = f("mol_c_per_m2").unwrap_or(95.0);
            Ok(ToolOutput::Json(ws.apply_actions(
                s("branch_id"),
                s("branch_name"),
                i("at_utc"),
                |run, event_at, seq| {
                    let cells = McpWorkspace::resolve_cells_arg(run, args)?;
                    Ok(vec![Event {
                        at: event_at,
                        sequence: seq,
                        action: Action::ApplyMulch {
                            cells,
                            mol_c_per_m2: mol_c,
                        },
                    }])
                },
            )?))
        }
        "mow_ground" => {
            let target_h = (f("target_height_cm").unwrap_or(5.0) / 100.0).clamp(0.01, 0.5);
            let remove = b("remove_clippings").unwrap_or(false);
            Ok(ToolOutput::Json(ws.apply_actions(
                s("branch_id"),
                s("branch_name"),
                i("at_utc"),
                |run, event_at, seq| {
                    let cells = McpWorkspace::resolve_cells_arg(run, args)?;
                    Ok(vec![Event {
                        at: event_at,
                        sequence: seq,
                        action: Action::MowGround {
                            cells,
                            target_height_m: target_h,
                            remove_clippings: remove,
                        },
                    }])
                },
            )?))
        }
        "prune_plant" => {
            let pid = PlantId(u("plant_id").ok_or("missing `plant_id`")? as u32);
            let frac_opt = f("fraction");
            let has_crown_shape = f("clearance_m").is_some()
                || f("max_height_m").is_some()
                || f("north_m").is_some()
                || f("east_m").is_some()
                || f("south_m").is_some()
                || f("west_m").is_some();
            if frac_opt.is_some() && has_crown_shape {
                return Err(
                    "specify either `fraction` OR crown shape parameters (`clearance_m`, `max_height_m`, `north_m`/`east_m`/`south_m`/`west_m`), not both".into(),
                );
            }
            if frac_opt.is_none() && !has_crown_shape {
                return Err(
                    "specify either `fraction` (0.01..0.99) or at least one crown shape parameter (`clearance_m`, `max_height_m`, `north_m`/`east_m`/`south_m`/`west_m`)".into(),
                );
            }
            let action = if let Some(frac) = frac_opt {
                Action::Prune {
                    plant: pid,
                    fraction: frac,
                }
            } else {
                Action::PruneCrown {
                    plant: pid,
                    clearance_m: f("clearance_m"),
                    max_height_m: f("max_height_m"),
                    north_m: f("north_m"),
                    east_m: f("east_m"),
                    south_m: f("south_m"),
                    west_m: f("west_m"),
                    leaf_remove_fraction: None,
                    wood_remove_fraction: None,
                }
            };
            Ok(ToolOutput::Json(ws.apply_actions(
                s("branch_id"),
                s("branch_name"),
                i("at_utc"),
                |_, event_at, seq| {
                    Ok(vec![Event {
                        at: event_at,
                        sequence: seq,
                        action,
                    }])
                },
            )?))
        }
        "thin_stems" => {
            let pid = PlantId(u("plant_id").ok_or("missing `plant_id`")? as u32);
            let action = if b("remove_entire").unwrap_or(false) {
                Action::Remove { plant: pid }
            } else {
                Action::ThinStems {
                    plant: pid,
                    stems: u("stems").unwrap_or(1).max(1) as u32,
                    fate: McpWorkspace::parse_stem_fate(s("fate"))?,
                }
            };
            Ok(ToolOutput::Json(ws.apply_actions(
                s("branch_id"),
                s("branch_name"),
                i("at_utc"),
                |_, event_at, seq| {
                    Ok(vec![Event {
                        at: event_at,
                        sequence: seq,
                        action,
                    }])
                },
            )?))
        }
        "place_building" => {
            let footprint: Vec<[f64; 2]> = if let Some(arr) =
                args.get("footprint_en_m").and_then(Value::as_array)
            {
                let mut pts = Vec::with_capacity(arr.len());
                for item in arr {
                    let pair = item
                        .as_array()
                        .ok_or("footprint_en_m must contain [east_m, north_m] pairs")?;
                    if pair.len() < 2 {
                        return Err("footprint point needs 2 coordinates".into());
                    }
                    pts.push([
                        pair[0].as_f64().ok_or("invalid east_m")?,
                        pair[1].as_f64().ok_or("invalid north_m")?,
                    ]);
                }
                pts
            } else if let (Some(w), Some(e), Some(so), Some(no)) =
                (f("west_m"), f("east_m"), f("south_m"), f("north_m"))
            {
                vec![[w, so], [e, so], [e, no], [w, no]]
            } else {
                return Err(
                    "provide `footprint_en_m` or (`west_m`, `east_m`, `south_m`, `north_m`)".into(),
                );
            };
            let prism = Prism {
                footprint_en_m: footprint,
                base_up_m: f("base_up_m").unwrap_or(0.0),
                top_up_m: f("top_up_m").unwrap_or(4.0),
            };
            Ok(ToolOutput::Json(ws.apply_actions(
                s("branch_id"),
                s("branch_name"),
                i("at_utc"),
                |_, event_at, seq| {
                    Ok(vec![Event {
                        at: event_at,
                        sequence: seq,
                        action: Action::PlaceBuilding { prism },
                    }])
                },
            )?))
        }
        "landscape_manage" => {
            let intervention = McpWorkspace::parse_landscape_intervention(args)?;
            Ok(ToolOutput::Json(ws.apply_actions(
                s("branch_id"),
                s("branch_name"),
                i("at_utc"),
                |run, event_at, seq| {
                    let cells = if let Some(arr) = args.get("cells").and_then(Value::as_array) {
                        arr.iter()
                            .filter_map(Value::as_u64)
                            .map(|c| c as u32)
                            .collect()
                    } else if b("all_cells").unwrap_or(false) {
                        let cfg = run
                            .cohort_landscape_config()
                            .ok_or("active project is not a cohort landscape")?;
                        (0..cfg.grid.columns * cfg.grid.rows).collect()
                    } else {
                        return Err("specify `cells` or `all_cells: true`".into());
                    };
                    Ok(vec![Event {
                        at: event_at,
                        sequence: seq,
                        action: Action::LandscapeManage {
                            cells,
                            intervention,
                        },
                    }])
                },
            )?))
        }
        "event_cancel" => {
            let at = i("at_utc").ok_or("missing `at_utc`")?;
            let seq = u("sequence").ok_or("missing `sequence`")? as u32;
            Ok(ToolOutput::Json(ws.cancel_event(
                s("branch_id"),
                at,
                seq,
            )?))
        }

        // --- Inspection, Scientific Diagnostics & Export ---
        "inspect_site" => Ok(ToolOutput::Json(ws.inspect_site())),
        "inspect_plants" => Ok(ToolOutput::Json(ws.inspect_plants(
            s("branch_id"),
            s("taxon"),
            s("form"),
            b("stressed_only").unwrap_or(false),
            u("plant_id").map(|v| v as u32),
            u("limit").unwrap_or(50) as usize,
        )?)),
        "inspect_soil" => Ok(ToolOutput::Json(ws.inspect_soil(
            s("branch_id"),
            f("east_m"),
            f("north_m"),
            f("top_m"),
            f("bottom_m"),
        )?)),
        "get_budgets" => Ok(ToolOutput::Json(ws.get_budgets(
            s("branch_id"),
            i("start_utc"),
            i("end_utc"),
        )?)),
        "analyze_sightline" => {
            let obs = parse_vec3(args.get("observer_enu_m"), "observer_enu_m")?;
            let tgt = parse_vec3(args.get("target_center_enu_m"), "target_center_enu_m")?;
            Ok(ToolOutput::Json(ws.analyze_sightline(
                s("branch_id"),
                obs,
                tgt,
                f("target_width_m").unwrap_or(2.0),
                f("target_height_m").unwrap_or(2.0),
                f("extinction_k").unwrap_or(0.5),
            )?))
        }
        "probe_microclimate" => {
            let e = f("east_m").ok_or("missing `east_m`")?;
            let n = f("north_m").ok_or("missing `north_m`")?;
            Ok(ToolOutput::Json(ws.probe_microclimate(
                s("branch_id"),
                e,
                n,
                f("height_m").unwrap_or(1.5),
            )?))
        }
        "climate_summary" => Ok(ToolOutput::Json(ws.climate_summary()?)),
        "export_csv" => Ok(ToolOutput::Json(
            ws.export_csv(s("branch_id"), s("out_path"))?,
        )),
        "export_report" => Ok(ToolOutput::Json(ws.export_report(s("out_path"))?)),
        "run_validation" => {
            let suite = s("suite").unwrap_or("scoreboard");
            let val = run_validation_json(suite)?;
            Ok(ToolOutput::Json(val))
        }

        // --- Live Desktop Studio Bridge ---
        "studio_connect" => {
            let explicit = s("session_file").map(Path::new);
            let mirror = b("mirror_mode").unwrap_or(true);
            let client = StudioClient::discover(explicit, mirror)?;
            ws.studio = Some(client);
            Ok(ToolOutput::Json(ws.studio_status_json()))
        }
        "studio_status" => Ok(ToolOutput::Json(ws.studio_status_json())),
        "studio_camera" => {
            let client = ws
                .studio
                .as_mut()
                .ok_or("not connected to EcoSim Studio; call `studio_connect` first")?;
            Ok(ToolOutput::Json(
                client.call("studio_camera", args.clone())?,
            ))
        }
        "studio_overlay" => {
            let mode = s("mode").ok_or("missing `mode`")?;
            let client = ws
                .studio
                .as_mut()
                .ok_or("not connected to EcoSim Studio; call `studio_connect` first")?;
            Ok(ToolOutput::Json(
                client.call("studio_overlay", json!({ "mode": mode }))?,
            ))
        }
        "studio_select" => {
            let client = ws
                .studio
                .as_mut()
                .ok_or("not connected to EcoSim Studio; call `studio_connect` first")?;
            Ok(ToolOutput::Json(
                client.call("studio_select", args.clone())?,
            ))
        }
        "studio_capture_view" => {
            let client = ws
                .studio
                .as_mut()
                .ok_or("not connected to EcoSim Studio; call `studio_connect` first")?;
            let res = client.call("studio_capture_view", json!({}))?;
            let png_b64 = res
                .get("png_base64")
                .and_then(Value::as_str)
                .ok_or("Studio returned no `png_base64` viewport image")?
                .to_string();
            let w = res.get("width").and_then(Value::as_u64).unwrap_or(0);
            let h = res.get("height").and_then(Value::as_u64).unwrap_or(0);
            let caption = format!(
                "Captured live EcoSim Studio 3D viewport ({w}×{h}, overlay={}, branch={})",
                res.get("overlay")
                    .and_then(Value::as_str)
                    .unwrap_or("natural"),
                res.get("branch_id")
                    .and_then(Value::as_str)
                    .unwrap_or("baseline"),
            );
            Ok(ToolOutput::Image {
                base64_png: png_b64,
                caption,
                meta: json!({
                    "width": w,
                    "height": h,
                    "overlay": res.get("overlay"),
                    "branch_id": res.get("branch_id"),
                    "at_utc": res.get("at_utc"),
                }),
            })
        }
        other => Err(DispatchError::UnknownTool(other.to_string())),
    }
}

fn compute_plant_positions(ws: &McpWorkspace, args: &Value) -> Result<Vec<[f64; 2]>, String> {
    if let Some(arr) = args.get("positions").and_then(Value::as_array)
        && !arr.is_empty()
    {
        let mut pts = Vec::with_capacity(arr.len());
        for item in arr {
            let pair = item
                .as_array()
                .ok_or("positions must contain [east_m, north_m] pairs")?;
            if pair.len() < 2 {
                return Err("position requires 2 coordinates".into());
            }
            pts.push([
                pair[0].as_f64().ok_or("invalid east_m")?,
                pair[1].as_f64().ok_or("invalid north_m")?,
            ]);
        }
        return Ok(pts);
    }
    let mode = args.get("mode").and_then(Value::as_str).unwrap_or("single");
    let run = &ws.active().run;
    let grid = run.garden().grid();
    let active_mask = run.active_cell_mask();
    let is_active_point = |e: f64, n: f64| -> bool {
        let Some(cell) = grid.locate(ecosim::Metres(e), ecosim::Metres(n)) else {
            return false;
        };
        active_mask
            .as_ref()
            .is_none_or(|mask| mask.get(cell.0 as usize).copied().unwrap_or(false))
    };
    let max_e = f64::from(grid.columns) * grid.width_m.0;
    let max_n = f64::from(grid.rows) * grid.width_m.0;

    match mode {
        "single" => {
            let e = args
                .get("east_m")
                .and_then(Value::as_f64)
                .unwrap_or(max_e * 0.5);
            let n = args
                .get("north_m")
                .and_then(Value::as_f64)
                .unwrap_or(max_n * 0.5);
            Ok(vec![[e, n]])
        }
        "rows" | "grid" => {
            let w = args.get("west_m").and_then(Value::as_f64).unwrap_or(1.0);
            let e_max = args
                .get("east_max_m")
                .and_then(Value::as_f64)
                .unwrap_or((max_e - 1.0).max(w));
            let s = args.get("south_m").and_then(Value::as_f64).unwrap_or(1.0);
            let n_max = args
                .get("north_max_m")
                .and_then(Value::as_f64)
                .unwrap_or((max_n - 1.0).max(s));
            let row_sp = args
                .get("row_spacing_m")
                .and_then(Value::as_f64)
                .unwrap_or(4.0)
                .max(0.5);
            let col_sp = args
                .get("col_spacing_m")
                .and_then(Value::as_f64)
                .unwrap_or(3.0)
                .max(0.5);
            let stagger = mode == "rows";
            let mut pts = Vec::new();
            let mut y = s;
            let mut row_idx = 0usize;
            while y <= n_max + 1e-6 && pts.len() < 400 {
                let mut x = w + if stagger && row_idx % 2 == 1 {
                    0.5 * col_sp
                } else {
                    0.0
                };
                while x <= e_max + 1e-6 && pts.len() < 400 {
                    if is_active_point(x, y) {
                        pts.push([x, y]);
                    }
                    x += col_sp;
                }
                y += row_sp;
                row_idx += 1;
            }
            if pts.is_empty() {
                return Err(
                    "row/grid pattern produced zero positions inside active plot bounds".into(),
                );
            }
            Ok(pts)
        }
        "nuclei" => {
            let cx = args
                .get("east_m")
                .and_then(Value::as_f64)
                .unwrap_or(max_e * 0.5);
            let cy = args
                .get("north_m")
                .and_then(Value::as_f64)
                .unwrap_or(max_n * 0.5);
            let r = args
                .get("col_spacing_m")
                .and_then(Value::as_f64)
                .unwrap_or(3.0)
                .max(0.5);
            let offsets = [[0.0, 0.0], [r, 0.0], [-r, 0.0], [0.0, r], [0.0, -r]];
            let pts: Vec<[f64; 2]> = offsets
                .into_iter()
                .map(|[dx, dy]| [cx + dx, cy + dy])
                .filter(|&[x, y]| is_active_point(x, y))
                .collect();
            if pts.is_empty() {
                return Err("nuclei cluster falls outside active plot bounds".into());
            }
            Ok(pts)
        }
        other => Err(format!("unknown plant_add mode `{other}`")),
    }
}

fn parse_vec3(v: Option<&Value>, label: &str) -> Result<[f64; 3], String> {
    let arr = v
        .and_then(Value::as_array)
        .ok_or_else(|| format!("missing `{label}` [east_m, north_m, height_m]"))?;
    if arr.len() < 3 {
        return Err(format!("`{label}` requires 3 numbers"));
    }
    Ok([
        arr[0].as_f64().ok_or("invalid x")?,
        arr[1].as_f64().ok_or("invalid y")?,
        arr[2].as_f64().ok_or("invalid z")?,
    ])
}

fn run_validation_json(suite: &str) -> Result<Value, String> {
    if !matches!(suite, "scoreboard" | "bio-accuracy" | "all") {
        return Err("suite must be `scoreboard`, `bio-accuracy`, or `all`".into());
    }
    let scoreboard = if matches!(suite, "scoreboard" | "all") {
        let rows = crate::scoreboard::collect_rows().map_err(|e| e.to_string())?;
        let engine_wins = rows.iter().filter(|r| r.winner == "engine").count();
        let baseline_wins = rows.iter().filter(|r| r.winner == "baseline").count();
        let ties = rows.iter().filter(|r| r.winner == "tie").count();
        Some(json!({
            "total_rows": rows.len(),
            "engine_wins": engine_wins,
            "baseline_wins": baseline_wins,
            "ties": ties,
        }))
    } else {
        None
    };
    let bio_accuracy = if matches!(suite, "bio-accuracy" | "all") {
        Some(
            crate::experiments::flux_towers::wet::pue::drought::bio_accuracy::report()
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    Ok(json!({
        "suite": suite,
        "scoreboard": scoreboard,
        "bio_accuracy": bio_accuracy,
    }))
}

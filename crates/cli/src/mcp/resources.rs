//! MCP Resources and Resource Templates for EcoSim.
use super::workspace::McpWorkspace;
use serde_json::{Value, json};

pub fn list_resources() -> Value {
    json!({
        "resources": [
            {
                "uri": "ecosim://species",
                "name": "Bundled Species Trait Library",
                "description": "Empirically sourced species library with evidence tiers, leaf light-response curves, allometry, and uncertainty bounds.",
                "mimeType": "application/json"
            },
            {
                "uri": "ecosim://session/state",
                "name": "Active Simulation State",
                "description": "Current project layout, playhead timestamp, active branch, plant & soil summaries, and conservation residuals.",
                "mimeType": "application/json"
            },
            {
                "uri": "ecosim://session/branches",
                "name": "Parallel Scenario Branches",
                "description": "Full counterfactual branch DAG with parent links, fork ticks, scheduled interventions, and comparative KPIs.",
                "mimeType": "application/json"
            },
            {
                "uri": "ecosim://models",
                "name": "Biophysical Models Catalog",
                "description": "List of all deterministic biophysical, ecological, and data models registered in this build.",
                "mimeType": "application/json"
            },
            {
                "uri": "ecosim://studio/status",
                "name": "Desktop Studio Agent Bridge Status",
                "description": "Connection status of the optional local EcoSim Desktop Studio live 3D viewport bridge.",
                "mimeType": "application/json"
            }
        ]
    })
}

pub fn list_resource_templates() -> Value {
    json!({
        "resourceTemplates": [
            {
                "uriTemplate": "ecosim://models/{name}",
                "name": "Biophysical Model Specification",
                "description": "Structured metadata, implementing Rust source path, primary citations, and domain limits for an EcoSim model component.",
                "mimeType": "application/json"
            },
            {
                "uriTemplate": "ecosim://species/{id}",
                "name": "Species Dossier",
                "description": "Full empirical trait record, references, evidence tier, and parameter uncertainty bounds for one species ID.",
                "mimeType": "application/json"
            }
        ]
    })
}

pub fn read_resource(ws: &mut McpWorkspace, uri: &str) -> Result<Value, String> {
    if uri == "ecosim://species" {
        let lib = ecosim::species_library::SpeciesLibrary::bundled().map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(&lib).map_err(|e| e.to_string())?;
        return Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "application/json",
                "text": text
            }]
        }));
    }
    if let Some(species_id) = uri.strip_prefix("ecosim://species/") {
        let lib = ecosim::species_library::SpeciesLibrary::bundled().map_err(|e| e.to_string())?;
        let rec = lib
            .get(species_id)
            .ok_or_else(|| format!("unknown species id `{species_id}`"))?;
        let text = serde_json::to_string_pretty(rec).map_err(|e| e.to_string())?;
        return Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "application/json",
                "text": text
            }]
        }));
    }
    if uri == "ecosim://session/state" {
        let text = serde_json::to_string_pretty(&ws.inspect_site()).map_err(|e| e.to_string())?;
        return Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "application/json",
                "text": text
            }]
        }));
    }
    if uri == "ecosim://session/branches" {
        let text =
            serde_json::to_string_pretty(&ws.branch_list_json()).map_err(|e| e.to_string())?;
        return Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "application/json",
                "text": text
            }]
        }));
    }
    if uri == "ecosim://models" {
        let specs: Vec<Value> = ecosim::MODELS
            .iter()
            .map(|spec| {
                json!({
                    "id": spec.id,
                    "title": spec.title,
                    "domain": spec.domain,
                    "source": spec.source,
                    "uri": format!("ecosim://models/{}", spec.id),
                })
            })
            .collect();
        let text = serde_json::to_string_pretty(&specs).map_err(|e| e.to_string())?;
        return Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "application/json",
                "text": text
            }]
        }));
    }
    if let Some(model_name) = uri.strip_prefix("ecosim://models/") {
        let spec =
            ecosim::model_spec(model_name).map_err(|_| format!("unknown model `{model_name}`"))?;
        let text = serde_json::to_string_pretty(spec).map_err(|e| e.to_string())?;
        return Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "application/json",
                "text": text
            }]
        }));
    }
    if uri == "ecosim://studio/status" {
        let val = ws.studio_status_json();
        let text = serde_json::to_string_pretty(&val).map_err(|e| e.to_string())?;
        return Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "application/json",
                "text": text
            }]
        }));
    }
    Err(format!("unknown resource URI `{uri}`"))
}

//! Import an integer Esri ASCII grid already registered to the plot-local metre frame.
pub(super) use crate::forest_map::read_raster;
use ecosim::{Grid, checksum, living::Run};
use serde_json::{Value, json};
use std::io::Write;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) fn derive(base: &[u8], legend: &[u8], raster: &[u8]) -> Result<Vec<u8>> {
    let mut scene: Value = serde_json::from_slice(base)?;
    let mut map: Value = serde_json::from_slice(legend)?;
    let object = map
        .as_object_mut()
        .ok_or("expected a community legend object")?;
    if object.contains_key("rows_north_to_south") || object.contains_key("import_source") {
        return Err("supply the legend separately from raster values and import metadata".into());
    }
    let grid: Grid = serde_json::from_value(
        object
            .get("grid")
            .ok_or("missing community legend grid")?
            .clone(),
    )?;
    let cells = read_raster(raster)?;
    if grid.columns != cells.grid.columns
        || grid.rows != cells.grid.rows
        || grid.width_m != cells.grid.width_m
    {
        return Err(
            "raster dimensions and cell width must match the community legend's stocking area"
                .into(),
        );
    }
    object.insert("rows_north_to_south".into(), json!(cells.rows));
    object.insert(
        "import_source".into(),
        import_source(base, legend, raster, cells.projected_map),
    );
    install(&mut scene, "opening_communities", map)
}

fn import_source(
    base: &[u8],
    legend: &[u8],
    raster: &[u8],
    projected_map: Option<ecosim::forest_map::ProjectedMapSource>,
) -> Value {
    json!(ecosim::living::CommunityImportSource {
        base_scenario_sha256: checksum(base),
        legend_sha256: checksum(legend),
        raster_sha256: checksum(raster),
        projected_map
    })
}

pub(super) fn install(scene: &mut Value, key: &str, map: Value) -> Result<Vec<u8>> {
    scene
        .as_object_mut()
        .ok_or("expected a living scenario object")?
        .insert(key.into(), map);
    let mut bytes = serde_json::to_vec(scene)?;
    bytes.push(b'\n');
    Run::from_json(&bytes)?;
    Ok(bytes)
}

pub(crate) fn import(base: &[u8], legend: &[u8], raster: &[u8]) -> Result<()> {
    std::io::stdout()
        .lock()
        .write_all(&derive(base, legend, raster)?)?;
    Ok(())
}

// Read the whitespace-separated activity, code, name and optional description.
// Quoted fields may contain spaces. LANDIS uses >> for headings and << for inline comments.
pub(super) fn landis_fields(line: &str) -> Result<Vec<String>> {
    let mut fields = Vec::new();
    let mut rest = line.trim();
    if rest.starts_with(">>") {
        return Ok(fields);
    }
    while !rest.is_empty() && !rest.starts_with("<<") {
        let (field, tail) = if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted.find('"').ok_or("unterminated quoted LANDIS field")?;
            (&quoted[..end], &quoted[end + 1..])
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            (&rest[..end], &rest[end..])
        };
        if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
            return Err("missing separator in LANDIS input".into());
        }
        fields.push(field.to_owned());
        rest = tail.trim_start();
    }
    Ok(fields)
}

#[derive(serde::Serialize)]
pub(super) struct RegionDefinition {
    pub(super) active: bool,
    pub(super) code: u32,
    pub(super) name: String,
    description: Option<String>,
}

pub(super) fn read_regions(legend: &[u8]) -> Result<Vec<RegionDefinition>> {
    let mut regions = Vec::new();
    let mut codes = std::collections::BTreeSet::new();
    let mut header = false;
    for line in std::str::from_utf8(legend)?
        .trim_start_matches('\u{feff}')
        .lines()
    {
        let f = landis_fields(line)?;
        if f.is_empty() {
            continue;
        }
        if !header {
            if f != ["LandisData", "Ecoregions"] {
                return Err("expected LandisData Ecoregions".into());
            }
            header = true;
            continue;
        }
        if !(3..=4).contains(&f.len()) {
            return Err(
                "expected ecoregion activity, code, name and optional quoted description".into(),
            );
        }
        let active = match f[0].to_ascii_lowercase().as_str() {
            "yes" => true,
            "no" => false,
            _ => return Err("expected yes or no ecoregion activity".into()),
        };
        let code = f[1].parse::<u32>()?;
        if !codes.insert(code) || f[2].trim().is_empty() {
            return Err("duplicate ecoregion code or empty region name".into());
        }
        regions.push(RegionDefinition {
            active,
            code,
            name: f[2].clone(),
            description: f.get(3).cloned(),
        });
    }
    if regions.is_empty() {
        return Err("empty ecoregion legend".into());
    }
    Ok(regions)
}

pub(crate) fn ecoregions(
    base: &[u8],
    legend: &[u8],
    raster: &[u8],
    source: &str,
) -> Result<Vec<u8>> {
    let regions = read_regions(legend)?;
    let cells = read_raster(raster)?;
    if cells.rows.iter().flatten().any(Option::is_none) {
        return Err("ecoregion NoData requires an explicit domain assignment".into());
    }
    let domain = json!({"model":ecosim::living::FOREST_DOMAIN_MODEL,"grid":cells.grid,
        "rows_north_to_south":cells.rows,"regions":regions,"source":source,
        "import_source":import_source(base,legend,raster,cells.projected_map)});
    install(&mut serde_json::from_slice(base)?, "forest_domain", domain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categorical_raster_preserves_orientation_empty_land_and_source_bytes() -> Result<()> {
        let native = include_bytes!("../../../data/mapped-forest.json");
        let mut base: Value = serde_json::from_slice(native)?;
        let mut legend = base
            .as_object_mut()
            .unwrap()
            .remove("opening_communities")
            .unwrap();
        let expected = legend
            .as_object_mut()
            .unwrap()
            .remove("rows_north_to_south")
            .unwrap();
        let raster = b"nrows 2\nNCols 3\ncellsize 100\nxllcenter 50\nyllcenter 50\nNODATA_value -9999\n20 0 20\n10 10 20\n";
        let projected = derive(
            &serde_json::to_vec(&base)?,
            &serde_json::to_vec(&legend)?,
            raster,
        )?;
        let run = Run::from_json(&projected)?;
        let direct = Run::from_json(native)?;
        assert_eq!(run.state().hash()?, direct.state().hash()?);
        let census = run.community_census()?;
        assert_eq!(
            serde_json::to_value(census.opening_codes_north_to_south)?,
            expected
        );
        assert_eq!(
            census.import_source.unwrap().raster_sha256,
            checksum(raster)
        );
        Ok(())
    }

    #[test]
    fn raster_preserves_missing_support_and_checks_registration() {
        let header = "nrows 1 ncols 1 cellsize 10 xllcorner 0 yllcorner 0";
        for bad in [
            format!("{header} 1.5"),
            format!("{header} 1 1"),
            format!("{header} xllcorner 0 1"),
            header.replace("xllcorner 0", "xllcorner 10") + " 1",
        ] {
            assert!(read_raster(bad.as_bytes()).is_err(), "{bad}");
        }
        assert_eq!(
            read_raster(format!("{header} nodata_value 0 0").as_bytes())
                .unwrap()
                .rows,
            vec![vec![None]]
        );
        assert_eq!(
            read_raster(format!("{header} 0").as_bytes()).unwrap().rows,
            vec![vec![Some(0)]]
        );
    }

    #[test]
    fn regional_marks_resolve_to_removals_only_on_the_selected_land() -> Result<()> {
        let base = include_bytes!("../../../data/mapped-forest.json");
        let legend = include_bytes!("../../../data/experiments/forest-ecoregions.txt");
        let raster = include_bytes!("../../../data/experiments/forest-ecoregions.asc");
        let source = ecoregions(base, legend, raster, "Synthetic test plot")?;
        let mut run = Run::from_json(&source)?;
        let start = run.state().at;
        let report = run.community_census()?.forest_domain.unwrap();
        assert_eq!(
            report.import_source.unwrap().legend_sha256,
            checksum(legend)
        );
        assert_eq!(report.regions[0].code, 0);
        assert!(report.regions[0].active);
        let plan = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/experiments/thin-terrace.json");
        let mut branch = run.fork(start)?;
        let events = branch.read_plan(&plan)?;
        branch.schedule_many(events)?;
        let end = branch.garden().end_exclusive();
        branch.seek(end)?;
        run.seek(end)?;
        let untreated = run.community_census()?.forest_domain.unwrap();
        let cut = branch.community_census()?.forest_domain.unwrap();
        assert_eq!(untreated.regions[0].stems - cut.regions[0].stems, 300);
        for (before, after) in untreated.regions[1..].iter().zip(&cut.regions[1..]) {
            assert_eq!(before.stems, after.stems);
            assert_eq!(before.structural_mol_c, after.structural_mol_c);
        }
        assert!(branch.read_plan(&plan).is_err()); // The original marking census is in the past.
        let missing = std::str::from_utf8(raster)?.replace("3 9 3", "3 -9999 3");
        assert!(ecoregions(base, legend, missing.as_bytes(), "Unknown area").is_err());
        Ok(())
    }
}

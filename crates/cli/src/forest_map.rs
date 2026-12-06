//! Exact windows of categorical Esri ASCII rasters. Only selected cells enter memory.
use ecosim::{
    Grid, Metres, checksum,
    forest_map::{ProjectedMapSource, ProjectedOrigin},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Read},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const FORMAT: &str = "projected-forest-raster";

pub(super) use ecosim::forest_map::CategoricalRaster as Raster;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RegisteredRaster {
    format: String,
    raster: Raster,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Window {
    origin: ProjectedOrigin,
    grid: Grid,
}

struct Hashed<R> {
    reader: R,
    sha: Sha256,
}
impl<R: Read> Read for Hashed<R> {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        let n = self.reader.read(target)?;
        self.sha.update(&target[..n]);
        Ok(n)
    }
}

// Reuse the token buffer across cells. Whitespace, rows and tokens can straddle reads.
fn token(reader: &mut impl BufRead, bytes: &mut Vec<u8>) -> io::Result<bool> {
    bytes.clear();
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(!bytes.is_empty());
        }
        let skipped = if bytes.is_empty() {
            chunk.iter().take_while(|c| c.is_ascii_whitespace()).count()
        } else {
            0
        };
        let data = &chunk[skipped..];
        let length = data
            .iter()
            .position(u8::is_ascii_whitespace)
            .unwrap_or(data.len());
        if bytes.len() + length > 4096 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "oversized ASCII grid token",
            ));
        }
        bytes.extend_from_slice(&data[..length]);
        let ended = length < data.len();
        reader.consume(skipped + length + usize::from(ended));
        if ended {
            return Ok(true);
        }
    }
}

fn offset(origin: f64, selected: f64, width: f64) -> Result<u32> {
    let cells = ((selected - origin) / width).round();
    let snapped = origin + cells * width;
    // Allow only decimal text/binary representation error, bounded far below one cell.
    let precision = 4. * f64::EPSILON * origin.abs().max(selected.abs()).max((cells * width).abs());
    if !snapped.is_finite()
        || !(0. ..=f64::from(u32::MAX)).contains(&cells)
        || (selected - snapped).abs() > precision.min(width * 1e-9)
    {
        return Err("requested corner is off the source grid or outside its extent".into());
    }
    Ok(cells as u32)
}

fn read_ascii(reader: impl Read, window: Option<&Window>) -> Result<(Raster, String, [u32; 4])> {
    let mut input = BufReader::new(Hashed {
        reader,
        sha: Sha256::new(),
    });
    let mut word = Vec::new();
    let mut fields = BTreeMap::new();
    while token(&mut input, &mut word)? {
        let key = std::str::from_utf8(&word)?
            .trim_start_matches('\u{feff}')
            .to_ascii_lowercase();
        if !matches!(
            key.as_str(),
            "ncols"
                | "nrows"
                | "xllcorner"
                | "yllcorner"
                | "xllcenter"
                | "yllcenter"
                | "cellsize"
                | "nodata_value"
        ) {
            break;
        }
        if !token(&mut input, &mut word)? {
            return Err("incomplete ASCII raster header".into());
        }
        if fields
            .insert(key, std::str::from_utf8(&word)?.to_owned())
            .is_some()
        {
            return Err("duplicate ASCII raster header field".into());
        }
    }
    let get = |key: &str| fields.get(key).ok_or("missing ASCII raster header field");
    let columns: u32 = get("ncols")?.parse()?;
    let rows: u32 = get("nrows")?.parse()?;
    let width: f64 = get("cellsize")?.parse()?;
    if !width.is_finite() || width <= 0. || columns == 0 || rows == 0 {
        return Err("invalid raster dimensions or spacing".into());
    }
    let (west, south) = match (
        fields.get("xllcorner"),
        fields.get("yllcorner"),
        fields.get("xllcenter"),
        fields.get("yllcenter"),
    ) {
        (Some(x), Some(y), None, None) => (x.parse::<f64>()?, y.parse::<f64>()?),
        (None, None, Some(x), Some(y)) => (
            x.parse::<f64>()? - width / 2.,
            y.parse::<f64>()? - width / 2.,
        ),
        _ => {
            return Err(
                "raster needs a matched lower-left corner or center coordinate pair".into(),
            );
        }
    };
    let (grid, col0, row0) = if let Some(window) = window {
        window.origin.validate(&window.grid)?;
        if window.grid.width_m.0 != width {
            return Err("projected window would require resampling".into());
        }
        (
            window.grid.clone(),
            offset(west, window.origin.west_m, width)?,
            offset(south, window.origin.south_m, width)?,
        )
    } else {
        if west != 0. || south != 0. {
            return Err("use forest-map-window to register a projected raster".into());
        }
        (
            Grid {
                columns,
                rows,
                width_m: Metres(width),
            },
            0,
            0,
        )
    };
    grid.cells()?;
    let col_end = col0
        .checked_add(grid.columns)
        .filter(|n| *n <= columns)
        .ok_or("window exceeds raster columns")?;
    let row_end = row0
        .checked_add(grid.rows)
        .filter(|n| *n <= rows)
        .ok_or("window exceeds raster rows")?;
    let nodata: f64 = fields
        .get("nodata_value")
        .map(String::as_str)
        .unwrap_or("-9999")
        .parse()?;
    let mut selected = Vec::with_capacity(grid.rows as usize);
    for north_index in 0..rows {
        let south_index = rows - 1 - north_index;
        let keep = (row0..row_end).contains(&south_index);
        let mut row = if keep {
            Vec::with_capacity(grid.columns as usize)
        } else {
            Vec::new()
        };
        for col in 0..columns {
            if word.is_empty() {
                return Err("raster has too few cells".into());
            }
            let field = std::str::from_utf8(&word)?;
            let number: f64 = field.parse()?;
            let value = if number == nodata || number.is_nan() && nodata.is_nan() {
                None
            } else {
                Some(
                    field
                        .parse::<u32>()
                        .map_err(|_| "raster requires unsigned integer map codes")?,
                )
            };
            if keep && (col0..col_end).contains(&col) {
                row.push(value);
            }
            token(&mut input, &mut word)?;
        }
        if keep {
            selected.push(row);
        }
    }
    if !word.is_empty() {
        return Err("raster has extra cells".into());
    }
    Ok((
        Raster {
            grid,
            rows: selected,
            projected_map: None,
        },
        format!("{:x}", input.into_inner().sha.finalize()),
        [columns, rows, col0, row0],
    ))
}

pub(super) fn read_raster(bytes: &[u8]) -> Result<Raster> {
    if bytes.starts_with(b"II") || bytes.starts_with(b"MM") {
        let cat = ecosim::formats::geotiff::import_categorical(bytes)?;
        let width_m = if cat.cell_size_x > 0.0 && (cat.cell_size_x - cat.cell_size_y).abs() < 1e-6 {
            cat.cell_size_x
        } else {
            return Err("categorical GeoTIFF requires square positive cell size".into());
        };
        let grid = Grid {
            columns: u32::try_from(cat.cols)?,
            rows: u32::try_from(cat.rows)?,
            width_m: Metres(width_m),
        };
        grid.cells()?;
        let mut rows = Vec::with_capacity(cat.rows);
        for r in 0..cat.rows {
            let mut row = Vec::with_capacity(cat.cols);
            for c in 0..cat.cols {
                let cell = match cat.values_north_to_south[r * cat.cols + c] {
                    None => None,
                    Some(v) => Some(
                        u32::try_from(v)
                            .map_err(|_| "categorical GeoTIFF requires unsigned integer codes")?,
                    ),
                };
                row.push(cell);
            }
            rows.push(row);
        }
        return Ok(Raster {
            grid,
            rows,
            projected_map: None,
        });
    }
    if bytes.iter().find(|c| !c.is_ascii_whitespace()) != Some(&b'{') {
        return Ok(read_ascii(bytes, None)?.0);
    }
    let registered: RegisteredRaster = serde_json::from_slice(bytes)?;
    let raster = registered.raster;
    if registered.format != FORMAT
        || raster.rows.len() != raster.grid.rows as usize
        || raster
            .rows
            .iter()
            .any(|r| r.len() != raster.grid.columns as usize)
    {
        return Err("invalid registered raster dimensions or format".into());
    }
    raster
        .projected_map
        .as_ref()
        .ok_or("registered raster has no source")?
        .validate(&raster.grid)?;
    Ok(raster)
}

fn metric_crs(bytes: &[u8], expected_epsg: u32) -> Result<()> {
    let crs: Value = serde_json::from_slice(bytes)?;
    let axes = crs
        .pointer("/coordinate_system/axis")
        .and_then(Value::as_array)
        .ok_or("missing projected CRS axes")?;
    let east_north_metres = axes.len() == 2
        && axes.iter().zip(["east", "north"]).all(|(axis, direction)| {
            let unit = &axis["unit"];
            axis["direction"] == direction
                && (unit == "metre"
                    || (unit["type"] == "LinearUnit"
                        && unit["conversion_factor"].as_f64() == Some(1.)))
        });
    let code = &crs["id"]["code"];
    let epsg = code.as_u64().or_else(|| code.as_str()?.parse().ok());
    if crs["type"] != "ProjectedCRS"
        || crs["id"]["authority"] != "EPSG"
        || epsg != Some(u64::from(expected_epsg))
        || crs
            .pointer("/coordinate_system/subtype")
            .and_then(Value::as_str)
            != Some("Cartesian")
        || !east_north_metres
    {
        return Err(
            "source needs the requested EPSG projected CRS with Cartesian east/north metre axes"
                .into(),
        );
    }
    Ok(())
}

pub(super) fn extract(
    reader: impl Read,
    crs: &[u8],
    requested: &[u8],
    source: &str,
) -> Result<Vec<u8>> {
    let window: Window = serde_json::from_slice(requested)?;
    metric_crs(crs, window.origin.epsg)?;
    let (
        mut raster,
        hash,
        [
            source_columns,
            source_rows,
            column_from_west,
            row_from_south,
        ],
    ) = read_ascii(reader, Some(&window))?;
    let record = ProjectedMapSource {
        origin: window.origin,
        source: source.to_owned(),
        source_raster_sha256: hash,
        source_crs_sha256: checksum(crs),
        source_columns,
        source_rows,
        column_from_west,
        row_from_south,
    };
    record.validate(&raster.grid)?;
    raster.projected_map = Some(record);
    let mut out = serde_json::to_vec(&RegisteredRaster {
        format: FORMAT.into(),
        raster,
    })?;
    out.push(b'\n');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{community_grid, reference_inventory};
    use ecosim::living::Run;
    use serde_json::json;

    const PATCH: &[u8] = include_bytes!("../../../data/experiments/projected-forest-window.json");
    const CRS: &[u8] = include_bytes!("../../../data/experiments/nad83-utm16n.projjson");
    const COVER: &[u8] = include_bytes!("../../../data/experiments/projected-communities.asc");
    const REGIONS: &[u8] = include_bytes!("../../../data/experiments/projected-ecoregions.asc");

    #[test]
    fn independent_layers_register_to_the_same_forest_and_harvest() -> Result<()> {
        let domain = extract(REGIONS, CRS, PATCH, "Synthetic region map")?;
        let cover = extract(COVER, CRS, PATCH, "Synthetic inventory map")?;
        let base = include_bytes!("../../../data/mapped-forest.json");
        let legend = include_bytes!("../../../data/experiments/forest-ecoregions.txt");
        let site = community_grid::ecoregions(base, legend, &domain, "Synthetic forest")?;
        let table = include_bytes!("../../../data/experiments/mapped-forest-stock.csv");
        let stock = include_bytes!("../../../data/experiments/mapped-forest-crosswalk.json");
        let scene = reference_inventory::derive(&site, table, &cover, stock)?;
        let mut run = Run::from_json(&scene)?;
        let census = run.community_census()?;
        let imported = census.import_source.unwrap().projected_map.unwrap();
        assert_eq!(imported.source_raster_sha256, checksum(COVER));
        assert_eq!(imported.source_crs_sha256, checksum(CRS));
        assert_eq!((imported.column_from_west, imported.row_from_south), (1, 1));
        let region = census
            .forest_domain
            .unwrap()
            .import_source
            .unwrap()
            .projected_map
            .unwrap();
        assert_eq!((region.column_from_west, region.row_from_south), (0, 1));
        assert_eq!(imported.origin, region.origin);
        let first = run.forest_stem_map(None)?;
        assert_eq!(
            first.rows_north_to_south,
            [
                vec![Some(200), None, Some(200)],
                vec![Some(500), Some(500), Some(200)]
            ]
        );
        let palms = run.forest_stem_map(Some("Synthetic palm class"))?;
        assert_eq!(
            palms.rows_north_to_south,
            [
                vec![Some(0), None, Some(0)],
                vec![Some(100), Some(100), Some(0)]
            ]
        );
        let plan = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/experiments/thin-terrace.json");
        let events = run.read_plan(&plan)?;
        run.schedule_many(events)?;
        run.seek(run.garden().end_exclusive())?;
        let after = run.forest_stem_map(None)?;
        assert_eq!(first.rows_north_to_south[0], after.rows_north_to_south[0]);
        let total = |row: &[Option<u64>]| row.iter().flatten().sum::<u64>();
        assert_eq!(
            total(&first.rows_north_to_south[1]) - total(&after.rows_north_to_south[1]),
            300
        );

        // Both shapes still fit the garden, but different windows may not be overlaid.
        let mut wrong: Value = serde_json::from_slice(&cover)?;
        wrong["raster"]["projected_map"]["origin"]["west_m"] = json!(500100);
        assert!(
            reference_inventory::derive(&site, table, &serde_json::to_vec(&wrong)?, stock).is_err()
        );
        Ok(())
    }

    #[test]
    fn categorical_window_rejects_reprojection_resampling_and_bad_source_data() -> Result<()> {
        let mut window: Value = serde_json::from_slice(PATCH)?;
        for (field, value) in [("west_m", 499999.0), ("south_m", 4900200.0)] {
            let mut shifted = window.clone();
            shifted["origin"][field] = json!(value);
            assert!(extract(COVER, CRS, &serde_json::to_vec(&shifted)?, "test").is_err());
        }
        window["grid"]["width_m"] = json!(200);
        assert!(extract(COVER, CRS, &serde_json::to_vec(&window)?, "test").is_err());
        for (key, bad) in [
            ("/type", "GeographicCRS"),
            ("/coordinate_system/axis/0/direction", "north"),
            ("/coordinate_system/axis/1/unit", "foot"),
        ] {
            let mut crs: Value = serde_json::from_slice(CRS)?;
            *crs.pointer_mut(key).unwrap() = json!(bad);
            assert!(extract(COVER, &serde_json::to_vec(&crs)?, PATCH, "test").is_err());
        }
        let mut other: Value = serde_json::from_slice(CRS)?;
        other["id"]["code"] = json!(26915);
        assert!(extract(COVER, &serde_json::to_vec(&other)?, PATCH, "test").is_err());
        let invalid = std::str::from_utf8(COVER)?.replacen("80 80", "X 80", 1);
        assert!(
            extract(
                invalid.as_bytes(),
                CRS,
                PATCH,
                "invalid cell outside window"
            )
            .is_err()
        );
        Ok(())
    }
}

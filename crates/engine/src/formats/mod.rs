//! Standard geospatial, CAD, and meteorological file importers (pure Rust, `#![forbid(unsafe_code)]`).
//!
//! Supported formats:
//! - **Parcel & Site Boundaries:** GeoJSON (`.geojson`/`.json`), KML (`.kml`), KMZ (`.kmz`),
//!   Esri Shapefile (`.shp` + `.dbf` + `.prj` or `.zip` bundle), and coordinate CSV/TXT.
//! - **Terrain Elevations (DEM & Contours):** GeoTIFF (`.tif`/`.tiff`, uncompressed, PackBits,
//!   Deflate, horizontal predictors 2 & 3, strips & tiles, WGS 84 / SIRGAS 2000 / UTM),
//!   Esri ASCII Grid (`.asc`), GeoJSON contours, ASCII DXF contours (`.dxf`), Shapefile
//!   contours (`.shp`/`.zip`), and numeric grid CSV/TXT.
//! - **Categorical Rasters (Soil / Ecoregions / LANDIS-II):** GeoTIFF (`.tif`/`.tiff`) and
//!   Esri ASCII Grid (`.asc`).
//! - **Weather & Climate:** EnergyPlus Weather (`.epw`), monthly CSV, and EcoSim Forcing JSON.
pub mod ascii_grid;
pub mod contours;
pub mod epw;
pub mod geotiff;
pub mod kml;
pub mod shapefile;
pub mod zip_reader;

use crate::geodesy::{CrsSpec, Wgs84Point, wgs84_to_utm};
use crate::solar::Site;
use crate::{Error, Result, checksum};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

/// Imported parcel boundary projected into plot-local East-North metres `[0..bbox_east_m, 0..bbox_north_m]`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImportedBoundary {
    pub format: String,
    pub crs: CrsSpec,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wgs84_ring: Option<Vec<Wgs84Point>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wgs84_holes: Vec<Vec<Wgs84Point>>,
    pub enu_ring: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enu_holes: Vec<Vec<[f64; 2]>>,
    pub origin: Wgs84Point,
    pub bbox_east_m: f64,
    pub bbox_north_m: f64,
    pub summary: String,
    pub source_sha256: String,
}

/// Rasterized plot mask derived from an [`ImportedBoundary`] at a chosen cell resolution.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RasterizedBoundary {
    pub origin_lat: f64,
    pub origin_lon: f64,
    pub columns: usize,
    pub rows: usize,
    pub width_m: f64,
    pub bbox_east_m: f64,
    pub bbox_north_m: f64,
    pub local_en: Vec<[f64; 2]>,
    pub active_rows_north_to_south: Vec<String>,
    pub active_cell_count: usize,
    pub total_cells: usize,
    pub active_area_m2: f64,
}

/// Resampled or interpolated terrain elevation vertex grid ready for `environment.geometry.terrain`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImportedElevationGrid {
    pub format: String,
    pub crs: CrsSpec,
    pub cols: usize,
    pub rows: usize,
    /// `(cols + 1) * (rows + 1)` vertices in south-to-north row-major order.
    pub vertex_up_m: Vec<f64>,
    pub min_elevation_m: f64,
    pub max_elevation_m: f64,
    pub source_width: usize,
    pub source_height: usize,
    pub summary: String,
    pub source_sha256: String,
}

/// Imported integer categorical raster (soil classes, ecoregions, LANDIS-II initial communities).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImportedCategoricalRaster {
    pub format: String,
    pub crs: CrsSpec,
    pub cols: usize,
    pub rows: usize,
    pub cell_size_x: f64,
    pub cell_size_y: f64,
    pub origin_x: f64,
    pub origin_y: f64,
    pub nodata: Option<i64>,
    pub values_north_to_south: Vec<Option<i64>>,
    pub distinct_codes: Vec<i64>,
    pub source_sha256: String,
}

/// Summarized monthly climate row (`month = 1..=12`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MonthlyClimateRow {
    pub month: u8,
    pub temp_c: f64,
    pub relative_humidity: f64,
    pub rain_m: f64,
    pub direct_ppfd_umol_m2_s: f64,
    pub diffuse_ppfd_umol_m2_s: f64,
    pub wind_speed_m_s: f64,
}

/// Imported meteorological data containing both 12-month summary and optional hourly forcing intervals.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImportedWeather {
    pub format: String,
    pub station_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<Site>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elevation_m: Option<f64>,
    pub timezone_offset_h: f64,
    pub months: Vec<MonthlyClimateRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forcing_intervals: Vec<Value>,
    pub summary: String,
    pub source_sha256: String,
}

/// Auto-detect and import a site boundary polygon from disk
/// (`.geojson`, `.json`, `.kml`, `.kmz`, `.shp`, `.zip`, `.csv`, `.txt`).
pub fn import_boundary_path(path: &Path, default_origin: Wgs84Point) -> Result<ImportedBoundary> {
    let label = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("boundary");
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext == "shp" {
        let (shp, dbf, prj) = shapefile::load_bundle_from_path(path)?;
        return shapefile::import_boundary(
            &shp,
            dbf.as_deref(),
            prj.as_deref(),
            default_origin,
            label,
        );
    }
    let bytes = std::fs::read(path)?;
    import_boundary_bytes(&bytes, label, default_origin)
}

/// Auto-detect and import a site boundary polygon from in-memory bytes.
pub fn import_boundary_bytes(
    bytes: &[u8],
    hint_name: &str,
    default_origin: Wgs84Point,
) -> Result<ImportedBoundary> {
    let low = hint_name.to_ascii_lowercase();
    if low.ends_with(".kmz") {
        return kml::import_kmz_boundary(bytes, hint_name);
    }
    if low.ends_with(".kml") {
        return kml::import_kml_boundary(bytes, hint_name);
    }
    if low.ends_with(".shp") {
        return shapefile::import_boundary(bytes, None, None, default_origin, hint_name);
    }
    if low.ends_with(".zip") || bytes.starts_with(b"PK\x03\x04") {
        // Distinguish KMZ vs zipped Shapefile by inspecting entries.
        let zip = zip_reader::ZipArchive::from_bytes(bytes)?;
        if zip.find_by_ext(".shp").is_some() {
            let (shp, dbf, prj) = shapefile::load_bundle_from_zip_bytes(bytes)?;
            return shapefile::import_boundary(
                &shp,
                dbf.as_deref(),
                prj.as_deref(),
                default_origin,
                hint_name,
            );
        }
        if zip.find_by_ext(".kml").is_some() {
            return kml::import_kmz_boundary(bytes, hint_name);
        }
        return Err(Error::Invalid(
            "ZIP archive contains neither a .shp Shapefile nor a .kml boundary",
        ));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| {
            Error::Invalid("boundary file is neither UTF-8 nor a supported binary GIS format")
        })?
        .trim_start_matches('\u{feff}')
        .trim();
    if text.starts_with("<?xml") || text.contains("<kml") || text.contains("<Polygon") {
        return kml::import_kml_boundary(bytes, hint_name);
    }
    if text.starts_with('{') || text.starts_with('[') {
        return import_geojson_boundary(bytes, hint_name);
    }
    import_csv_boundary(bytes, default_origin, hint_name)
}

/// Auto-detect and import terrain elevations from disk
/// (`.tif`, `.tiff`, `.asc`, `.geojson`, `.json`, `.dxf`, `.shp`, `.zip`, `.csv`, `.txt`).
pub fn import_elevation_path(
    path: &Path,
    target_cols: usize,
    target_rows: usize,
    target_width_m: f64,
    origin: Wgs84Point,
) -> Result<ImportedElevationGrid> {
    let label = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("elevation");
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "tif" | "tiff" => {
            let bytes = std::fs::read(path)?;
            geotiff::import_elevation(
                &bytes,
                target_cols,
                target_rows,
                target_width_m,
                origin,
                label,
            )
        }
        "asc" => {
            let bytes = std::fs::read(path)?;
            let prj = std::fs::read_to_string(path.with_extension("prj"))
                .or_else(|_| std::fs::read_to_string(path.with_extension("PRJ")))
                .ok();
            ascii_grid::import_elevation(
                &bytes,
                prj.as_deref(),
                target_cols,
                target_rows,
                target_width_m,
                origin,
                label,
            )
        }
        "dxf" => {
            let bytes = std::fs::read(path)?;
            contours::import_dxf_contours(
                &bytes,
                target_cols,
                target_rows,
                target_width_m,
                origin,
                label,
            )
        }
        "geojson" | "json" => {
            let bytes = std::fs::read(path)?;
            contours::import_geojson_contours(
                &bytes,
                target_cols,
                target_rows,
                target_width_m,
                origin,
                label,
            )
        }
        "shp" | "zip" => {
            let (shp, dbf, prj) = shapefile::load_bundle_from_path(path)?;
            shapefile::import_contour_elevation(
                &shp,
                dbf.as_deref(),
                prj.as_deref(),
                target_cols,
                target_rows,
                target_width_m,
                origin,
                label,
            )
        }
        _ => {
            let bytes = std::fs::read(path)?;
            if bytes.starts_with(b"II") || bytes.starts_with(b"MM") {
                geotiff::import_elevation(
                    &bytes,
                    target_cols,
                    target_rows,
                    target_width_m,
                    origin,
                    label,
                )
            } else if std::str::from_utf8(&bytes)
                .ok()
                .is_some_and(|s| s.to_ascii_lowercase().contains("ncols"))
            {
                ascii_grid::import_elevation(
                    &bytes,
                    None,
                    target_cols,
                    target_rows,
                    target_width_m,
                    origin,
                    label,
                )
            } else {
                import_csv_elevation(&bytes, target_cols, target_rows, label)
            }
        }
    }
}

/// Auto-detect and import a categorical raster (`.tif`, `.tiff`, `.asc`).
pub fn import_categorical_raster_path(path: &Path) -> Result<ImportedCategoricalRaster> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let bytes = std::fs::read(path)?;
    if ext == "tif" || ext == "tiff" || bytes.starts_with(b"II") || bytes.starts_with(b"MM") {
        geotiff::import_categorical(&bytes)
    } else {
        let prj = std::fs::read_to_string(path.with_extension("prj"))
            .or_else(|_| std::fs::read_to_string(path.with_extension("PRJ")))
            .ok();
        ascii_grid::import_categorical(&bytes, prj.as_deref())
    }
}

/// Auto-detect and import weather data (`.epw`, `.csv`, `.json`).
pub fn import_weather_path(path: &Path) -> Result<ImportedWeather> {
    let label = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("weather");
    let bytes = std::fs::read(path)?;
    import_weather_bytes(&bytes, label)
}

pub fn import_weather_bytes(bytes: &[u8], hint_name: &str) -> Result<ImportedWeather> {
    let low = hint_name.to_ascii_lowercase();
    let head = std::str::from_utf8(&bytes[..bytes.len().min(64)])
        .unwrap_or("")
        .trim_start_matches('\u{feff}');
    if low.ends_with(".epw")
        || head
            .trim_start()
            .to_ascii_uppercase()
            .starts_with("LOCATION,")
    {
        epw::import_epw(bytes, hint_name)
    } else {
        epw::import_csv_or_json_weather(bytes, hint_name)
    }
}

/// Rasterize an [`ImportedBoundary`] (including any inner holes) onto a cell mask at `cell_m`.
pub fn rasterize_boundary(boundary: &ImportedBoundary, cell_m: f64) -> Result<RasterizedBoundary> {
    if !cell_m.is_finite() || cell_m <= 0.0 {
        return Err(Error::Invalid("cell size must be positive"));
    }
    if boundary.enu_ring.len() < 3 {
        return Err(Error::Invalid(
            "boundary polygon requires at least 3 vertices",
        ));
    }
    let span_e = boundary.bbox_east_m;
    let span_n = boundary.bbox_north_m;
    if span_e < 1e-3 || span_n < 1e-3 {
        return Err(Error::Invalid("boundary polygon has zero width or height"));
    }
    let raw_cols = (span_e / cell_m).ceil() as usize;
    let raw_rows = (span_n / cell_m).ceil() as usize;
    if raw_cols > 200 || raw_rows > 200 {
        return Err(Error::Invalid(
            "boundary grid exceeds 200×200 cells; increase cell size",
        ));
    }
    let cols = raw_cols.max(1);
    let rows = raw_rows.max(1);
    let pad_e = 0.5 * (cols as f64 * cell_m - span_e);
    let pad_n = 0.5 * (rows as f64 * cell_m - span_n);

    let shifted_outer: Vec<[f64; 2]> = boundary
        .enu_ring
        .iter()
        .map(|&[e, n]| [e + pad_e, n + pad_n])
        .collect();
    let shifted_holes: Vec<Vec<[f64; 2]>> = boundary
        .enu_holes
        .iter()
        .map(|h| h.iter().map(|&[e, n]| [e + pad_e, n + pad_n]).collect())
        .collect();

    let mut active_rows = Vec::with_capacity(rows);
    let mut active_count = 0usize;
    for north_idx in 0..rows {
        let south_row = rows - 1 - north_idx;
        let cy = (south_row as f64 + 0.5) * cell_m;
        let mut line = String::with_capacity(cols);
        for col in 0..cols {
            let cx = (col as f64 + 0.5) * cell_m;
            let inside = point_in_polygon(cx, cy, &shifted_outer)
                && !shifted_holes.iter().any(|h| point_in_polygon(cx, cy, h));
            if inside {
                line.push('1');
                active_count += 1;
            } else {
                line.push('0');
            }
        }
        active_rows.push(line);
    }
    if active_count == 0 {
        return Err(Error::Invalid(
            "boundary polygon is smaller than one cell; reduce cell size",
        ));
    }

    Ok(RasterizedBoundary {
        origin_lat: boundary.origin.latitude_deg,
        origin_lon: boundary.origin.longitude_deg,
        columns: cols,
        rows,
        width_m: cell_m,
        bbox_east_m: span_e,
        bbox_north_m: span_n,
        local_en: shifted_outer,
        active_rows_north_to_south: active_rows,
        active_cell_count: active_count,
        total_cells: cols * rows,
        active_area_m2: active_count as f64 * cell_m * cell_m,
    })
}

pub(crate) fn point_in_polygon(x: f64, y: f64, poly: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (poly[i][0], poly[i][1]);
        let (xj, yj) = (poly[j][0], poly[j][1]);
        let intersects = ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn import_geojson_boundary(bytes: &[u8], label: &str) -> Result<ImportedBoundary> {
    let root: Value = serde_json::from_slice(bytes)?;
    let (name, outer_raw, holes_raw) = extract_geojson_polygon(&root).ok_or(Error::Invalid(
        "GeoJSON contains no Polygon or MultiPolygon",
    ))?;
    let to_wgs = |ring: &[Value]| -> Result<Vec<Wgs84Point>> {
        let mut pts = Vec::with_capacity(ring.len());
        for c in ring {
            let arr = c
                .as_array()
                .ok_or(Error::Invalid("GeoJSON coordinate must be an array"))?;
            if arr.len() < 2 {
                continue;
            }
            let lon = arr[0]
                .as_f64()
                .ok_or(Error::Invalid("GeoJSON invalid longitude"))?;
            let lat = arr[1]
                .as_f64()
                .ok_or(Error::Invalid("GeoJSON invalid latitude"))?;
            let pt = Wgs84Point {
                latitude_deg: lat,
                longitude_deg: lon,
            };
            pt.validate()?;
            pts.push(pt);
        }
        if pts.len() >= 4
            && (pts[0].latitude_deg - pts[pts.len() - 1].latitude_deg).abs() < 1e-9
            && (pts[0].longitude_deg - pts[pts.len() - 1].longitude_deg).abs() < 1e-9
        {
            pts.pop();
        }
        Ok(pts)
    };
    let outer = to_wgs(&outer_raw)?;
    if outer.len() < 3 {
        return Err(Error::Invalid(
            "GeoJSON Polygon requires at least 3 vertices",
        ));
    }
    let mut holes = Vec::new();
    for hr in holes_raw {
        let h = to_wgs(&hr)?;
        if h.len() >= 3 {
            holes.push(h);
        }
    }
    build_georeferenced_boundary(
        "geojson",
        CrsSpec::Wgs84,
        name,
        outer,
        holes,
        label,
        checksum(bytes),
    )
}

type GeoJsonPolygon = (Option<String>, Vec<Value>, Vec<Vec<Value>>);
type NormalizedEnuRings = (Vec<[f64; 2]>, Vec<Vec<[f64; 2]>>, f64, f64);

fn extract_geojson_polygon(node: &Value) -> Option<GeoJsonPolygon> {
    let obj = node.as_object()?;
    let t = obj.get("type").and_then(Value::as_str)?;
    match t {
        "FeatureCollection" => {
            for f in obj.get("features")?.as_array()? {
                if let Some(res) = extract_geojson_polygon(f) {
                    return Some(res);
                }
            }
            None
        }
        "Feature" => {
            let name = obj
                .get("properties")
                .and_then(Value::as_object)
                .and_then(|p| {
                    p.get("name")
                        .or_else(|| p.get("nome"))
                        .or_else(|| p.get("title"))
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                });
            let (_, outer, holes) = extract_geojson_polygon(obj.get("geometry")?)?;
            Some((name, outer, holes))
        }
        "Polygon" => {
            let rings = obj.get("coordinates")?.as_array()?;
            let outer = rings.first()?.as_array()?.clone();
            let holes = rings
                .iter()
                .skip(1)
                .filter_map(|r| r.as_array().cloned())
                .collect();
            Some((None, outer, holes))
        }
        "MultiPolygon" => {
            let polys = obj.get("coordinates")?.as_array()?;
            let first = polys.first()?.as_array()?;
            let outer = first.first()?.as_array()?.clone();
            let holes = first
                .iter()
                .skip(1)
                .filter_map(|r| r.as_array().cloned())
                .collect();
            Some((None, outer, holes))
        }
        _ => None,
    }
}

fn import_csv_boundary(
    bytes: &[u8],
    default_origin: Wgs84Point,
    label: &str,
) -> Result<ImportedBoundary> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::Invalid("CSV boundary is not valid UTF-8"))?
        .trim_start_matches('\u{feff}');
    let mut pairs = Vec::new();
    for line in text.lines() {
        let c = line.trim();
        if c.is_empty() || c.starts_with('#') {
            continue;
        }
        let cleaned = c.replace([';', '\t'], ",");
        let parts: Vec<&str> = if cleaned.contains(',') {
            cleaned
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect()
        } else {
            cleaned.split_whitespace().collect()
        };
        if parts.len() < 2 {
            continue;
        }
        if let (Ok(a), Ok(b)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>())
            && a.is_finite()
            && b.is_finite()
        {
            pairs.push([a, b]);
        }
    }
    if pairs.len() >= 4
        && (pairs[0][0] - pairs[pairs.len() - 1][0]).abs() < 1e-9
        && (pairs[0][1] - pairs[pairs.len() - 1][1]).abs() < 1e-9
    {
        pairs.pop();
    }
    if pairs.len() < 3 {
        return Err(Error::Invalid(
            "CSV boundary requires at least 3 valid coordinate pairs",
        ));
    }
    let (mut min_a, mut max_a, mut min_b, mut max_b) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for &[a, b] in &pairs {
        min_a = min_a.min(a);
        max_a = max_a.max(a);
        min_b = min_b.min(b);
        max_b = max_b.max(b);
    }
    let in_deg = (-90.0..=90.0).contains(&min_a)
        && (-90.0..=90.0).contains(&max_a)
        && (-180.0..=180.0).contains(&min_b)
        && (-180.0..=180.0).contains(&max_b);
    let looks_local_metric =
        min_a >= -1.0 && min_b >= -1.0 && (max_a - min_a) >= 2.0 && (max_b - min_b) >= 2.0;
    let all_lat_lon = in_deg && !looks_local_metric;
    let digest = checksum(bytes);
    if all_lat_lon {
        let wgs = pairs
            .into_iter()
            .map(|[lat, lon]| Wgs84Point {
                latitude_deg: lat,
                longitude_deg: lon,
            })
            .collect();
        build_georeferenced_boundary("csv", CrsSpec::Wgs84, None, wgs, Vec::new(), label, digest)
    } else {
        build_local_boundary(
            "csv",
            None,
            pairs,
            Vec::new(),
            default_origin,
            label,
            digest,
        )
    }
}

fn import_csv_elevation(
    bytes: &[u8],
    target_cols: usize,
    target_rows: usize,
    label: &str,
) -> Result<ImportedElevationGrid> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::Invalid("elevation CSV is not valid UTF-8"))?
        .trim_start_matches('\u{feff}');
    let mut rows: Vec<Vec<f64>> = Vec::new();
    for line in text.lines() {
        let c = line.trim();
        if c.is_empty() || c.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = c
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() < 2 || parts[0].parse::<f64>().is_err() {
            continue;
        }
        let vals: Vec<f64> = parts
            .iter()
            .filter_map(|p| p.parse::<f64>().ok().filter(|v| v.is_finite()))
            .collect();
        if vals.len() >= 2 {
            rows.push(vals);
        }
    }
    if rows.len() < 2 || rows[0].len() < 2 {
        return Err(Error::Invalid(
            "elevation CSV requires at least a 2×2 numeric grid",
        ));
    }
    let src_r = rows.len();
    let src_c = rows[0].len();
    let mut flat = Vec::with_capacity(src_r * src_c);
    for r in &rows {
        for c in 0..src_c {
            flat.push(
                r.get(c)
                    .copied()
                    .unwrap_or_else(|| *r.last().unwrap_or(&0.0)),
            );
        }
    }
    let (vertex_up_m, _) = resample_raster_to_vertices(
        &flat,
        src_c,
        src_r,
        CrsSpec::LocalEnu,
        None,
        target_cols,
        target_rows,
        1.0,
        Wgs84Point {
            latitude_deg: 0.0,
            longitude_deg: 0.0,
        },
    );
    let min_e = vertex_up_m.iter().copied().fold(f64::INFINITY, f64::min);
    let max_e = vertex_up_m
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    Ok(ImportedElevationGrid {
        format: "csv".to_string(),
        crs: CrsSpec::LocalEnu,
        cols: target_cols,
        rows: target_rows,
        vertex_up_m,
        min_elevation_m: min_e,
        max_elevation_m: max_e,
        source_width: src_c,
        source_height: src_r,
        summary: format!(
            "Imported {src_c}×{src_r} elevation CSV ({min_e:.1}–{max_e:.1} m) from {label}"
        ),
        source_sha256: checksum(bytes),
    })
}

pub(crate) fn build_georeferenced_boundary(
    format: &str,
    crs: CrsSpec,
    name: Option<String>,
    wgs_outer: Vec<Wgs84Point>,
    wgs_holes: Vec<Vec<Wgs84Point>>,
    label: &str,
    source_sha256: String,
) -> Result<ImportedBoundary> {
    if wgs_outer.len() < 3 {
        return Err(Error::Invalid("boundary requires at least 3 vertices"));
    }
    // Compute origin at the true ENU bounding-box center so georeferenced DEMs and contours align
    // with zero offset even on asymmetric polygons and across the ±180° antimeridian.
    let first = wgs_outer[0];
    let mut raw_outer = Vec::with_capacity(wgs_outer.len());
    for pt in &wgs_outer {
        let [e, north] = pt.east_north_from(first)?;
        raw_outer.push([e.0, north.0]);
    }
    let (mut min_e, mut max_e, mut min_n, mut max_n) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for &[e, n] in &raw_outer {
        min_e = min_e.min(e);
        max_e = max_e.max(e);
        min_n = min_n.min(n);
        max_n = max_n.max(n);
    }
    let origin = first.offset_east_north(0.5 * (min_e + max_e), 0.5 * (min_n + max_n))?;
    raw_outer.clear();
    for pt in &wgs_outer {
        let [e, north] = pt.east_north_from(origin)?;
        raw_outer.push([e.0, north.0]);
    }
    let mut raw_holes = Vec::with_capacity(wgs_holes.len());
    for hole in &wgs_holes {
        let mut h = Vec::with_capacity(hole.len());
        for pt in hole {
            let [e, north] = pt.east_north_from(origin)?;
            h.push([e.0, north.0]);
        }
        raw_holes.push(h);
    }
    let (enu_ring, enu_holes, bbox_e, bbox_n) = normalize_enu_rings(raw_outer, raw_holes)?;
    let title = name.as_deref().unwrap_or(label).to_string();
    Ok(ImportedBoundary {
        format: format.to_string(),
        crs,
        name,
        wgs84_ring: Some(wgs_outer),
        wgs84_holes: wgs_holes,
        enu_ring,
        enu_holes,
        origin,
        bbox_east_m: bbox_e,
        bbox_north_m: bbox_n,
        summary: format!(
            "Imported {} boundary ({}, {:.0} × {:.0} m) from {title}",
            format.to_ascii_uppercase(),
            crs.label(),
            bbox_e,
            bbox_n
        ),
        source_sha256,
    })
}

pub(crate) fn build_local_boundary(
    format: &str,
    name: Option<String>,
    outer: Vec<[f64; 2]>,
    holes: Vec<Vec<[f64; 2]>>,
    default_origin: Wgs84Point,
    label: &str,
    source_sha256: String,
) -> Result<ImportedBoundary> {
    let (enu_ring, enu_holes, bbox_e, bbox_n) = normalize_enu_rings(outer, holes)?;
    let title = name.as_deref().unwrap_or(label).to_string();
    Ok(ImportedBoundary {
        format: format.to_string(),
        crs: CrsSpec::LocalEnu,
        name,
        wgs84_ring: None,
        wgs84_holes: Vec::new(),
        enu_ring,
        enu_holes,
        origin: default_origin,
        bbox_east_m: bbox_e,
        bbox_north_m: bbox_n,
        summary: format!(
            "Imported {} local boundary ({:.0} × {:.0} m) from {title}",
            format.to_ascii_uppercase(),
            bbox_e,
            bbox_n
        ),
        source_sha256,
    })
}

fn normalize_enu_rings(
    outer: Vec<[f64; 2]>,
    holes: Vec<Vec<[f64; 2]>>,
) -> Result<NormalizedEnuRings> {
    if outer.len() < 3 {
        return Err(Error::Invalid(
            "boundary polygon requires at least 3 vertices",
        ));
    }
    let mut min_e = f64::INFINITY;
    let mut min_n = f64::INFINITY;
    let mut max_e = f64::NEG_INFINITY;
    let mut max_n = f64::NEG_INFINITY;
    for &[e, n] in &outer {
        min_e = min_e.min(e);
        min_n = min_n.min(n);
        max_e = max_e.max(e);
        max_n = max_n.max(n);
    }
    let bbox_e = max_e - min_e;
    let bbox_n = max_n - min_n;
    if bbox_e < 1e-3 || bbox_n < 1e-3 {
        return Err(Error::Invalid("boundary polygon has zero width or height"));
    }
    let norm_outer = outer
        .into_iter()
        .map(|[e, n]| [e - min_e, n - min_n])
        .collect();
    let norm_holes = holes
        .into_iter()
        .map(|h| h.into_iter().map(|[e, n]| [e - min_e, n - min_n]).collect())
        .collect();
    Ok((norm_outer, norm_holes, bbox_e, bbox_n))
}

/// Fill isolated `None` (NoData) pixels iteratively from valid 4-neighbors so DEM meshes have no NaNs.
pub(crate) fn fill_nodata_grid(
    values: &[Option<f64>],
    width: usize,
    height: usize,
) -> Result<Vec<f64>> {
    let mut valid_sum = 0.0;
    let mut valid_cnt = 0usize;
    for v in values.iter().flatten() {
        valid_sum += *v;
        valid_cnt += 1;
    }
    if valid_cnt == 0 {
        return Err(Error::Invalid("raster contains only NoData cells"));
    }
    let mean = valid_sum / valid_cnt as f64;
    if valid_cnt == values.len() {
        return Ok(values.iter().map(|v| v.unwrap_or(mean)).collect());
    }
    let mut cur = values.to_vec();
    let mut next = cur.clone();
    for _ in 0..32 {
        let mut remaining = 0usize;
        for r in 0..height {
            for c in 0..width {
                let idx = r * width + c;
                if cur[idx].is_some() {
                    next[idx] = cur[idx];
                    continue;
                }
                let mut sum = 0.0;
                let mut cnt = 0.0;
                if c > 0
                    && let Some(v) = cur[idx - 1]
                {
                    sum += v;
                    cnt += 1.0;
                }
                if c + 1 < width
                    && let Some(v) = cur[idx + 1]
                {
                    sum += v;
                    cnt += 1.0;
                }
                if r > 0
                    && let Some(v) = cur[idx - width]
                {
                    sum += v;
                    cnt += 1.0;
                }
                if r + 1 < height
                    && let Some(v) = cur[idx + width]
                {
                    sum += v;
                    cnt += 1.0;
                }
                if cnt > 0.0 {
                    next[idx] = Some(sum / cnt);
                } else {
                    next[idx] = None;
                    remaining += 1;
                }
            }
        }
        std::mem::swap(&mut cur, &mut next);
        if remaining == 0 {
            break;
        }
    }
    Ok(cur.into_iter().map(|v| v.unwrap_or(mean)).collect())
}

/// Bilinearly resample a north-to-south raster onto EcoSim's `(cols + 1) x (rows + 1)`
/// south-to-north vertex grid. Returns `(vertices, was_georeferenced_window)`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn resample_raster_to_vertices(
    src: &[f64],
    src_w: usize,
    src_h: usize,
    crs: CrsSpec,
    geo_transform: Option<[f64; 6]>,
    target_cols: usize,
    target_rows: usize,
    target_width_m: f64,
    origin: Wgs84Point,
) -> (Vec<f64>, bool) {
    let vx = target_cols + 1;
    let vy = target_rows + 1;

    // Attempt exact georeferenced window lookup when CRS and GeoTransform overlap the target site.
    if let Some(gt) = geo_transform
        && crs != CrsSpec::LocalEnu
        && target_width_m > 0.0
    {
        let det = gt[1] * gt[5] - gt[2] * gt[4];
        if det.abs() > 1e-18 {
            let site_w = target_cols as f64 * target_width_m;
            let site_h = target_rows as f64 * target_width_m;
            let world_to_pixel = |e_offset: f64, n_offset: f64| -> Option<(f64, f64)> {
                let wgs = origin.offset_east_north(e_offset, n_offset).ok()?;
                let (wx, wy) = match crs {
                    CrsSpec::Wgs84 => (wgs.longitude_deg, wgs.latitude_deg),
                    CrsSpec::Utm {
                        zone,
                        south_hemisphere,
                    } => {
                        let [e, n] = wgs84_to_utm(wgs, zone, south_hemisphere).ok()?;
                        (e, n)
                    }
                    CrsSpec::LocalEnu => return None,
                };
                let dx = wx - gt[0];
                let dy = wy - gt[3];
                let px = (gt[5] * dx - gt[2] * dy) / det - 0.5;
                let py = (-gt[4] * dx + gt[1] * dy) / det - 0.5;
                Some((px, py))
            };

            if let Some((cx, cy)) = world_to_pixel(0.0, 0.0)
                && cx >= -0.5
                && cx <= src_w as f64 - 0.5
                && cy >= -0.5
                && cy <= src_h as f64 - 0.5
            {
                let mut out = vec![0.0; vx * vy];
                let mut ok = true;
                for r in 0..vy {
                    let n_off = r as f64 * target_width_m - 0.5 * site_h;
                    for c in 0..vx {
                        let e_off = c as f64 * target_width_m - 0.5 * site_w;
                        if let Some((px, py)) = world_to_pixel(e_off, n_off) {
                            out[r * vx + c] = round2(sample_bilinear(src, src_w, src_h, px, py));
                        } else {
                            ok = false;
                            break;
                        }
                    }
                    if !ok {
                        break;
                    }
                }
                if ok {
                    return (out, true);
                }
            }
        }
    }

    // Fallback: span full source raster extent onto the plot's vertex grid.
    let mut out = vec![0.0; vx * vy];
    for r in 0..vy {
        // Source is north-to-south; EcoSim vertex_up_m is south-to-north.
        let fy = (1.0 - r as f64 / target_rows.max(1) as f64) * (src_h - 1) as f64;
        for c in 0..vx {
            let fx = (c as f64 / target_cols.max(1) as f64) * (src_w - 1) as f64;
            out[r * vx + c] = round2(sample_bilinear(src, src_w, src_h, fx, fy));
        }
    }
    (out, false)
}

fn sample_bilinear(src: &[f64], w: usize, h: usize, fx: f64, fy: f64) -> f64 {
    let x = fx.clamp(0.0, (w - 1) as f64);
    let y = fy.clamp(0.0, (h - 1) as f64);
    let x0 = (x.floor() as usize).min(w - 1);
    let y0 = (y.floor() as usize).min(h - 1);
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = x - x0 as f64;
    let ty = y - y0 as f64;
    let z00 = src[y0 * w + x0];
    let z10 = src[y0 * w + x1];
    let z01 = src[y1 * w + x0];
    let z11 = src[y1 * w + x1];
    let top = z00 + (z10 - z00) * tx;
    let bot = z01 + (z11 - z01) * tx;
    top + (bot - top) * ty
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sp_origin() -> Wgs84Point {
        Wgs84Point {
            latitude_deg: -23.5505,
            longitude_deg: -46.6333,
        }
    }

    #[test]
    fn imports_kml_and_kmz_with_hole_and_rasterizes() -> Result<()> {
        let kml_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2">
  <Document>
    <name>CAR Parcel Mata Atlantica</name>
    <Placemark>
      <name>Gleba 1</name>
      <Polygon>
        <outerBoundaryIs>
          <LinearRing>
            <coordinates>
              -46.6340,-23.5510,760 -46.6320,-23.5510,760 -46.6320,-23.5495,760 -46.6340,-23.5495,760 -46.6340,-23.5510,760
            </coordinates>
          </LinearRing>
        </outerBoundaryIs>
        <innerBoundaryIs>
          <LinearRing>
            <coordinates>
              -46.6333,-23.5505,760 -46.6327,-23.5505,760 -46.6327,-23.5500,760 -46.6333,-23.5500,760 -46.6333,-23.5505,760
            </coordinates>
          </LinearRing>
        </innerBoundaryIs>
      </Polygon>
    </Placemark>
  </Document>
</kml>"#;
        let b = import_boundary_bytes(kml_xml.as_bytes(), "parcel.kml", sp_origin())?;
        assert_eq!(b.format, "kml");
        assert_eq!(b.enu_ring.len(), 4);
        assert_eq!(b.enu_holes.len(), 1);
        assert!(b.bbox_east_m > 180.0 && b.bbox_east_m < 230.0);
        assert!(b.bbox_north_m > 140.0 && b.bbox_north_m < 190.0);
        let mask = rasterize_boundary(&b, 10.0)?;
        assert!(mask.active_cell_count > 100);
        assert!(mask.active_cell_count < mask.total_cells); // hole excluded!

        // Now wrap inside a Deflate-compressed KMZ archive
        let kmz = zip_reader::build_zip(&[("doc.kml", kml_xml.as_bytes(), true)]);
        let b_kmz = import_boundary_bytes(&kmz, "parcel.kmz", sp_origin())?;
        assert_eq!(b_kmz.format, "kmz");
        assert_eq!(b_kmz.enu_ring.len(), 4);
        assert!((b_kmz.bbox_east_m - b.bbox_east_m).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn imports_shapefile_polygon_zip_with_sirgas2000_utm_prj_and_dbf() -> Result<()> {
        // Construct a valid binary .shp Polygon (type 5) in SIRGAS 2000 UTM 23S
        let pts = [
            [333_200.0f64, 7_394_500.0],
            [333_200.0, 7_394_650.0],
            [333_400.0, 7_394_650.0],
            [333_400.0, 7_394_500.0],
            [333_200.0, 7_394_500.0],
        ];
        let shp = build_test_polygon_shp(&pts);
        let dbf = build_test_dbf("NOME", "Reserva_SP");
        let prj = r#"PROJCS["SIRGAS_2000_UTM_Zone_23S",GEOGCS["GCS_SIRGAS_2000",DATUM["D_SIRGAS_2000",SPHEROID["GRS_1980",6378137.0,298.257222101]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",500000.0],PARAMETER["False_Northing",10000000.0],PARAMETER["Central_Meridian",-45.0],PARAMETER["Scale_Factor",0.9996],PARAMETER["Latitude_Of_Origin",0.0],UNIT["Meter",1.0]]"#;
        let zip_bytes = zip_reader::build_zip(&[
            ("sicar/area.shp", &shp, true),
            ("sicar/area.dbf", &dbf, true),
            ("sicar/area.prj", prj.as_bytes(), false),
        ]);
        let b = import_boundary_bytes(&zip_bytes, "sicar_car.zip", sp_origin())?;
        assert_eq!(b.format, "shapefile");
        assert_eq!(
            b.crs,
            CrsSpec::Utm {
                zone: 23,
                south_hemisphere: true
            }
        );
        assert_eq!(b.name.as_deref(), Some("Reserva_SP"));
        // UTM 23S grid convergence at -46.63° (~0.65°) adds ~2.3 m to the ENU north bbox.
        assert!(
            (b.bbox_east_m - 201.7).abs() < 2.0,
            "bbox_e={}",
            b.bbox_east_m
        );
        assert!(
            (b.bbox_north_m - 152.3).abs() < 2.0,
            "bbox_n={}",
            b.bbox_north_m
        );
        assert!((b.origin.latitude_deg - (-23.5505)).abs() < 0.02);
        Ok(())
    }

    #[test]
    fn imports_geotiff_deflate_packbits_predictor_and_categorical() -> Result<()> {
        // 4x4 float32 DEM sloping 100 m (north) down to 130 m (south) with Deflate + GeoKeys (EPSG:4326)
        let values: Vec<f32> = (0..16)
            .map(|i| {
                let r = i / 4;
                let c = i % 4;
                100.0 + r as f32 * 10.0 + c as f32 * 2.0
            })
            .collect();
        let tif_deflate = build_test_geotiff_f32(4, 4, &values, 8, 1, 4326);
        let grid = geotiff::import_elevation(&tif_deflate, 3, 3, 10.0, sp_origin(), "dem.tif")?;
        assert_eq!(grid.vertex_up_m.len(), 16);
        // South-west corner (r=0 in vertex_up_m = south = row 3 of TIFF) should be 130.0
        assert!(
            (grid.vertex_up_m[0] - 130.0).abs() < 0.05,
            "sw={}",
            grid.vertex_up_m[0]
        );
        // North-east corner (r=3, c=3 = row 0, col 3 of TIFF) should be 106.0
        assert!(
            (grid.vertex_up_m[15] - 106.0).abs() < 0.05,
            "ne={}",
            grid.vertex_up_m[15]
        );

        // Test PackBits + u16 categorical raster
        let cat_tif = build_test_geotiff_u16_packbits(
            4,
            4,
            &[1, 1, 2, 2, 1, 1, 2, 2, 3, 3, 4, 4, 3, 3, 4, 4],
        );
        let cat = geotiff::import_categorical(&cat_tif)?;
        assert_eq!(cat.cols, 4);
        assert_eq!(cat.rows, 4);
        assert_eq!(cat.distinct_codes, vec![1, 2, 3, 4]);

        // Test Deflate + Floating-point Predictor 3
        let tif_pred3 = build_test_geotiff_f32(4, 4, &values, 8, 3, 31983);
        let parsed = geotiff::GeoTiffRaster::parse(&tif_pred3)?;
        assert_eq!(
            parsed.crs,
            CrsSpec::Utm {
                zone: 23,
                south_hemisphere: true
            }
        );
        for (idx, expected) in values.iter().enumerate() {
            let got = parsed.values[idx].unwrap();
            assert!(
                (got - f64::from(*expected)).abs() < 1e-4,
                "idx={idx} got={got}"
            );
        }
        Ok(())
    }

    #[test]
    fn imports_esri_ascii_dem_and_categorical() -> Result<()> {
        let asc = "\
ncols 3
nrows 3
xllcorner 0.0
yllcorner 0.0
cellsize 10.0
NODATA_value -9999
100 105 110
110 -9999 120
120 125 130
";
        let dem =
            ascii_grid::import_elevation(asc.as_bytes(), None, 4, 4, 5.0, sp_origin(), "site.asc")?;
        assert_eq!(dem.vertex_up_m.len(), 25);
        assert!((dem.min_elevation_m - 100.0).abs() < 0.05);
        assert!((dem.max_elevation_m - 130.0).abs() < 0.05);

        let cat = ascii_grid::import_categorical(asc.as_bytes(), None)?;
        assert_eq!(cat.values_north_to_south[4], None);
        assert_eq!(cat.distinct_codes, vec![100, 105, 110, 120, 125, 130]);
        Ok(())
    }

    #[test]
    fn interpolates_dxf_and_geojson_contours() -> Result<()> {
        // Two horizontal contour lines: south y=0 at z=10m, north y=100 at z=50m
        let dxf = "\
0
SECTION
2
ENTITIES
0
LWPOLYLINE
38
10.0
10
0.0
20
0.0
10
100.0
20
0.0
0
LWPOLYLINE
38
50.0
10
0.0
20
100.0
10
100.0
20
100.0
0
ENDSEC
0
EOF
";
        let grid = contours::import_dxf_contours(
            dxf.as_bytes(),
            4,
            4,
            25.0,
            sp_origin(),
            "topografia.dxf",
        )?;
        assert_eq!(grid.vertex_up_m.len(), 25);
        // South row ~ 10 m, middle row ~ 30 m, north row ~ 50 m
        assert!(
            (grid.vertex_up_m[2] - 10.0).abs() < 1.0,
            "south={}",
            grid.vertex_up_m[2]
        );
        assert!(
            (grid.vertex_up_m[12] - 30.0).abs() < 2.5,
            "mid={}",
            grid.vertex_up_m[12]
        );
        assert!(
            (grid.vertex_up_m[22] - 50.0).abs() < 1.0,
            "north={}",
            grid.vertex_up_m[22]
        );

        let gj = r#"{
          "type": "FeatureCollection",
          "features": [
            {"type": "Feature", "properties": {"cota": 20}, "geometry": {"type": "LineString", "coordinates": [[-46.6338, -23.5509], [-46.6328, -23.5509]]}},
            {"type": "Feature", "properties": {"cota": 60}, "geometry": {"type": "LineString", "coordinates": [[-46.6338, -23.5501], [-46.6328, -23.5501]]}}
          ]
        }"#;
        let g2 = contours::import_geojson_contours(
            gj.as_bytes(),
            4,
            4,
            25.0,
            sp_origin(),
            "curvas.geojson",
        )?;
        assert!(
            g2.max_elevation_m > 58.0 && g2.min_elevation_m < 22.0,
            "min={} max={}",
            g2.min_elevation_m,
            g2.max_elevation_m
        );
        Ok(())
    }

    #[test]
    fn imports_epw_weather_hourly_and_monthly_summary() -> Result<()> {
        let mut epw = String::from(
            "LOCATION,Sao Paulo,SP,BRA,INMET,837810,-23.55,-46.63,-3.0,760.0\n\
             DESIGN CONDITIONS,0\n\
             TYPICAL/EXTREME PERIODS,0\n\
             GROUND TEMPERATURES,0\n\
             HOLIDAYS/DAYLIGHT SAVINGS,No,0,0,0\n\
             COMMENTS 1,Test EPW\n\
             COMMENTS 2,EcoSim unit test\n\
             DATA PERIODS,1,1,Data,Wednesday,1/1,12/31\n",
        );
        // Generate 48 hours across January & July
        for (month, temp) in [(1u32, 26.0), (7u32, 16.0)] {
            for h in 1..=24u32 {
                let ghi = if (7..=17).contains(&h) { 500.0 } else { 0.0 };
                let dni = if (7..=17).contains(&h) { 400.0 } else { 0.0 };
                let dhi = if (7..=17).contains(&h) { 100.0 } else { 0.0 };
                let rain = if h == 15 { 4.0 } else { 0.0 };
                // 35 columns (0..=34)
                epw.push_str(&format!(
                    "2025,{month},1,{h},0,?,{temp:.1},15.0,75,101325,0,0,0,{ghi:.0},{dni:.0},{dhi:.0},0,0,0,0,90,3.0,5,5,10,77777,9,999999999,0,0.1,0,88,0,{rain:.1},1\n"
                ));
            }
        }
        let w = import_weather_bytes(epw.as_bytes(), "sao_paulo.epw")?;
        assert_eq!(w.format, "epw");
        // Jan 1 and Jul 1 are separated by ~6 months (> 48 h gap), so forcing keeps the
        // longest contiguous span (24 h) instead of fabricating fake timestamps, while
        // the 12-month climatology table still summarizes both January and July accurately.
        assert_eq!(w.forcing_intervals.len(), 24);
        assert_eq!(w.months.len(), 12);
        assert!((w.months[0].temp_c - 26.0).abs() < 0.01);
        assert!((w.months[6].temp_c - 16.0).abs() < 0.01);
        assert!((w.months[0].rain_m - 0.004).abs() < 1e-6);
        assert!(w.months[0].direct_ppfd_umol_m2_s > 700.0);
        assert!((w.site.unwrap().latitude_deg - (-23.55)).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn epw_fills_short_gaps_and_uses_solar_elevation_for_ghi_only_dni() -> Result<()> {
        let mut epw = String::from(
            "\u{feff}LOCATION,Sao Paulo,SP,BRA,INMET,837810,-23.55,-46.63,-3.0,760.0\n\
             DESIGN CONDITIONS,0\n\
             TYPICAL/EXTREME PERIODS,0\n\
             GROUND TEMPERATURES,0\n\
             HOLIDAYS/DAYLIGHT SAVINGS,No,0,0,0\n\
             COMMENTS 1,Gap test\n\
             COMMENTS 2,GHI-only DNI check\n\
             DATA PERIODS,1,1,Data,Wednesday,1/1,12/31\n",
        );
        // 2 days (46 raw rows: skip hours 12 and 13 on Jan 1 to test 2-hour gap filling).
        // Daytime rows carry GHI=700, DNI=0 (missing), DHI=150 so GHI-only DNI fallback runs.
        for day in 1..=2u32 {
            for h in 1..=24u32 {
                if day == 1 && (h == 12 || h == 13) {
                    continue;
                }
                let (ghi, dhi) = if (7..=17).contains(&h) {
                    (700.0, 150.0)
                } else {
                    (0.0, 0.0)
                };
                epw.push_str(&format!(
                    "2025,1,{day},{h},0,?,27.0,18.0,70,101325,0,0,0,{ghi:.0},9999,{dhi:.0},0,0,0,0,90,2.5,5,5,10,77777,9,999999999,0,0.1,0,88,0,0.0,1\n"
                ));
            }
        }
        let w = import_weather_bytes(epw.as_bytes(), "gap.epw")?;
        // 48 contiguous hourly intervals (2 missing hours on Jan 1 filled cleanly)
        assert_eq!(w.forcing_intervals.len(), 48);
        for pair in w.forcing_intervals.windows(2) {
            assert_eq!(pair[0]["end"].as_i64(), pair[1]["start"].as_i64());
        }
        // Hour 10 on Jan 1 (index 9) has horizontal beam 550 W/m² and sin(elev) < 1,
        // so direct_normal > 550 * 2.04
        let dni_ppfd = w.forcing_intervals[9]["direct_normal_ppfd"]
            .as_f64()
            .unwrap();
        assert!(
            dni_ppfd > 550.0 * 2.04,
            "expected solar-elevation DNI boost, got {dni_ppfd}"
        );
        Ok(())
    }

    #[test]
    fn formats_audit_edge_cases_bom_appledouble_local_csv_and_sparse_geotiff() -> Result<()> {
        // 1. KML with UTF-8 BOM and spaces around commas in coordinate tuples
        let kml = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<kml><Document><Placemark><Polygon><outerBoundaryIs><LinearRing><coordinates>
-46.6338, -23.5508, 760  -46.6328, -23.5508, 760  -46.6328, -23.5500, 760  -46.6338, -23.5500, 760
</coordinates></LinearRing></outerBoundaryIs></Polygon></Placemark></Document></kml>";
        let kb = import_boundary_bytes(kml.as_bytes(), "spaced.kml", sp_origin())?;
        assert_eq!(kb.format, "kml");
        assert!(kb.bbox_east_m > 80.0 && kb.bbox_north_m > 70.0);

        // 2. KMZ containing a root-level macOS AppleDouble `._parcel.kml` before the real `parcel.kml`
        let kmz = zip_reader::build_zip(&[
            (
                "._parcel.kml",
                b"not xml appledouble garbage".as_slice(),
                false,
            ),
            ("parcel.kml", kml.as_bytes(), true),
        ]);
        let kmzb = import_boundary_bytes(&kmz, "mac.kmz", sp_origin())?;
        assert_eq!(kmzb.format, "kmz");
        assert!(kmzb.bbox_east_m > 80.0);

        // 3. Small local metric CSV (0..40 m, 0..30 m) must NOT be misclassified as WGS 84 lat/lon!
        let local_csv = "\u{feff}east,north\n0,0\n40,0\n40,30\n0,30\n";
        let lb = import_boundary_bytes(local_csv.as_bytes(), "garden.csv", sp_origin())?;
        assert_eq!(lb.crs, CrsSpec::LocalEnu);
        assert!((lb.bbox_east_m - 40.0).abs() < 1e-6);
        assert!((lb.bbox_north_m - 30.0).abs() < 1e-6);

        // 4. Sparse GeoTIFF strip (offset=0, count=0 for strip 0; valid strip 1) decodes cleanly
        let sparse = build_sparse_geotiff_f32();
        let parsed = geotiff::GeoTiffRaster::parse(&sparse)?;
        assert_eq!(parsed.width, 2);
        assert_eq!(parsed.height, 2);
        assert_eq!(parsed.values[0], None);
        assert_eq!(parsed.values[1], None);
        assert_eq!(parsed.values[2], Some(15.0));
        assert_eq!(parsed.values[3], Some(25.0));
        Ok(())
    }

    fn build_sparse_geotiff_f32() -> Vec<u8> {
        let mut strip1 = Vec::new();
        strip1.extend_from_slice(&15.0f32.to_le_bytes());
        strip1.extend_from_slice(&25.0f32.to_le_bytes());
        let mut file = Vec::new();
        file.extend_from_slice(b"II");
        file.extend_from_slice(&42u16.to_le_bytes());
        file.extend_from_slice(&8u32.to_le_bytes());
        let num_entries: u16 = 8;
        file.extend_from_slice(&num_entries.to_le_bytes());
        let data_start = (8 + 2 + usize::from(num_entries) * 12 + 4) as u32;
        let offsets_off = data_start;
        let counts_off = data_start + 8;
        let strip1_off = data_start + 16;
        let mut push_tag = |tag: u16, ty: u16, cnt: u32, val: u32| {
            file.extend_from_slice(&tag.to_le_bytes());
            file.extend_from_slice(&ty.to_le_bytes());
            file.extend_from_slice(&cnt.to_le_bytes());
            file.extend_from_slice(&val.to_le_bytes());
        };
        push_tag(256, 4, 1, 2);
        push_tag(257, 4, 1, 2);
        push_tag(258, 3, 1, 32);
        push_tag(259, 3, 1, 1); // Uncompressed
        push_tag(273, 4, 2, offsets_off);
        push_tag(278, 4, 1, 1); // 1 row per strip => 2 strips
        push_tag(279, 4, 2, counts_off);
        push_tag(339, 3, 1, 3); // IEEE float
        file.extend_from_slice(&0u32.to_le_bytes());
        // StripOffsets: [0 (sparse), strip1_off]
        file.extend_from_slice(&0u32.to_le_bytes());
        file.extend_from_slice(&strip1_off.to_le_bytes());
        // StripByteCounts: [0 (sparse), 8]
        file.extend_from_slice(&0u32.to_le_bytes());
        file.extend_from_slice(&(strip1.len() as u32).to_le_bytes());
        file.extend_from_slice(&strip1);
        file
    }

    // --- Synthetic binary fixture builders for unit tests ---

    fn build_test_polygon_shp(ring: &[[f64; 2]]) -> Vec<u8> {
        let mut rec = Vec::new();
        rec.extend_from_slice(&5i32.to_le_bytes()); // Polygon
        let min_x = ring.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let min_y = ring.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let max_x = ring.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
        let max_y = ring.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        for v in [min_x, min_y, max_x, max_y] {
            rec.extend_from_slice(&v.to_le_bytes());
        }
        rec.extend_from_slice(&1i32.to_le_bytes()); // num_parts
        rec.extend_from_slice(&(ring.len() as i32).to_le_bytes()); // num_points
        rec.extend_from_slice(&0i32.to_le_bytes()); // part 0
        for &[x, y] in ring {
            rec.extend_from_slice(&x.to_le_bytes());
            rec.extend_from_slice(&y.to_le_bytes());
        }
        let mut out = vec![0u8; 100];
        out[0..4].copy_from_slice(&9994i32.to_be_bytes());
        let total_words = ((100 + 8 + rec.len()) / 2) as i32;
        out[24..28].copy_from_slice(&total_words.to_be_bytes());
        out[28..32].copy_from_slice(&1000i32.to_le_bytes());
        out[32..36].copy_from_slice(&5i32.to_le_bytes());
        out[36..44].copy_from_slice(&min_x.to_le_bytes());
        out[44..52].copy_from_slice(&min_y.to_le_bytes());
        out[52..60].copy_from_slice(&max_x.to_le_bytes());
        out[60..68].copy_from_slice(&max_y.to_le_bytes());
        out.extend_from_slice(&1i32.to_be_bytes());
        out.extend_from_slice(&((rec.len() / 2) as i32).to_be_bytes());
        out.extend_from_slice(&rec);
        out
    }

    fn build_test_dbf(field_name: &str, value: &str) -> Vec<u8> {
        let mut out = vec![0u8; 32];
        out[0] = 3; // dBASE III
        out[4..8].copy_from_slice(&1u32.to_le_bytes()); // 1 record
        out[8..10].copy_from_slice(&65u16.to_le_bytes()); // header_len = 32 + 32 + 1
        out[10..12].copy_from_slice(&17u16.to_le_bytes()); // record_len = 1 + 16
        let mut desc = [0u8; 32];
        let nb = field_name.as_bytes();
        desc[..nb.len().min(11)].copy_from_slice(&nb[..nb.len().min(11)]);
        desc[11] = b'C';
        desc[16] = 16;
        out.extend_from_slice(&desc);
        out.push(0x0D);
        out.push(b' ');
        let mut val_buf = [b' '; 16];
        let vb = value.as_bytes();
        val_buf[..vb.len().min(16)].copy_from_slice(&vb[..vb.len().min(16)]);
        out.extend_from_slice(&val_buf);
        out.push(0x1A);
        out
    }

    fn build_test_geotiff_f32(
        w: usize,
        h: usize,
        vals: &[f32],
        compression: u16,
        predictor: u16,
        epsg: u16,
    ) -> Vec<u8> {
        let mut raw = Vec::with_capacity(w * h * 4);
        if predictor == 3 {
            // Apply TIFF floating-point horizontal predictor (MSB-first planes + byte delta)
            for r in 0..h {
                let mut planes = vec![0u8; w * 4];
                for c in 0..w {
                    let b = vals[r * w + c].to_le_bytes();
                    for plane in 0..4 {
                        planes[plane * w + c] = b[3 - plane];
                    }
                }
                for i in (1..planes.len()).rev() {
                    planes[i] = planes[i].wrapping_sub(planes[i - 1]);
                }
                raw.extend_from_slice(&planes);
            }
        } else {
            for &v in vals {
                raw.extend_from_slice(&v.to_le_bytes());
            }
        }
        let payload = if compression == 8 {
            miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6)
        } else {
            raw
        };
        let geo_key_id: u16 = if epsg >= 10000 { 3072 } else { 2048 };
        let geokeys: [u16; 8] = [1, 1, 0, 1, geo_key_id, 0, 1, epsg];
        let mut file = Vec::new();
        file.extend_from_slice(b"II");
        file.extend_from_slice(&42u16.to_le_bytes());
        file.extend_from_slice(&8u32.to_le_bytes()); // IFD at offset 8
        let num_entries: u16 = 10;
        file.extend_from_slice(&num_entries.to_le_bytes());
        let data_start = 8 + 2 + usize::from(num_entries) * 12 + 4;
        let geokeys_off = data_start as u32;
        let payload_off = (data_start + geokeys.len() * 2) as u32;
        let mut push_tag = |tag: u16, ty: u16, cnt: u32, val: u32| {
            file.extend_from_slice(&tag.to_le_bytes());
            file.extend_from_slice(&ty.to_le_bytes());
            file.extend_from_slice(&cnt.to_le_bytes());
            file.extend_from_slice(&val.to_le_bytes());
        };
        push_tag(256, 4, 1, w as u32);
        push_tag(257, 4, 1, h as u32);
        push_tag(258, 3, 1, 32);
        push_tag(259, 3, 1, u32::from(compression));
        push_tag(273, 4, 1, payload_off);
        push_tag(278, 4, 1, h as u32);
        push_tag(279, 4, 1, payload.len() as u32);
        push_tag(317, 3, 1, u32::from(predictor));
        push_tag(339, 3, 1, 3); // IEEE float
        push_tag(34735, 3, geokeys.len() as u32, geokeys_off);
        file.extend_from_slice(&0u32.to_le_bytes()); // next IFD = 0
        for k in geokeys {
            file.extend_from_slice(&k.to_le_bytes());
        }
        file.extend_from_slice(&payload);
        file
    }

    fn build_test_geotiff_u16_packbits(w: usize, h: usize, vals: &[u16]) -> Vec<u8> {
        let mut raw = Vec::new();
        for &v in vals {
            raw.extend_from_slice(&v.to_le_bytes());
        }
        // Simple PackBits literal block (N = len - 1)
        let mut pb = Vec::new();
        pb.push((raw.len() - 1) as u8);
        pb.extend_from_slice(&raw);

        let mut file = Vec::new();
        file.extend_from_slice(b"II");
        file.extend_from_slice(&42u16.to_le_bytes());
        file.extend_from_slice(&8u32.to_le_bytes());
        let num_entries: u16 = 7;
        file.extend_from_slice(&num_entries.to_le_bytes());
        let payload_off = (8 + 2 + usize::from(num_entries) * 12 + 4) as u32;
        let mut push_tag = |tag: u16, ty: u16, cnt: u32, val: u32| {
            file.extend_from_slice(&tag.to_le_bytes());
            file.extend_from_slice(&ty.to_le_bytes());
            file.extend_from_slice(&cnt.to_le_bytes());
            file.extend_from_slice(&val.to_le_bytes());
        };
        push_tag(256, 4, 1, w as u32);
        push_tag(257, 4, 1, h as u32);
        push_tag(258, 3, 1, 16);
        push_tag(259, 3, 1, 32773); // PackBits
        push_tag(273, 4, 1, payload_off);
        push_tag(278, 4, 1, h as u32);
        push_tag(279, 4, 1, pb.len() as u32);
        file.extend_from_slice(&0u32.to_le_bytes());
        file.extend_from_slice(&pb);
        file
    }
}

//! Esri ASCII Grid (`.asc`) elevation and categorical raster parser.
use super::{
    ImportedCategoricalRaster, ImportedElevationGrid, fill_nodata_grid, resample_raster_to_vertices,
};
use crate::geodesy::{CrsSpec, Wgs84Point};
use crate::{Error, Result, checksum};
use std::collections::{BTreeMap, BTreeSet};

/// Parsed Esri ASCII Grid raster in north-to-south row-major order.
#[derive(Clone, Debug)]
pub struct AsciiGrid {
    pub ncols: usize,
    pub nrows: usize,
    pub xllcorner: f64,
    pub yllcorner: f64,
    pub dx: f64,
    pub dy: f64,
    pub nodata: Option<f64>,
    pub values: Vec<Option<f64>>,
    pub crs: CrsSpec,
}

impl AsciiGrid {
    pub fn parse(bytes: &[u8], prj_wkt: Option<&str>) -> Result<Self> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| Error::Invalid("Esri ASCII grid is not valid UTF-8"))?
            .trim_start_matches('\u{feff}');
        let mut header: BTreeMap<String, String> = BTreeMap::new();
        let mut data_tokens = Vec::new();
        let mut reading_header = true;

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if reading_header {
                let mut parts = line.split_whitespace();
                if let (Some(k), Some(v), None) = (parts.next(), parts.next(), parts.next()) {
                    let key = k.to_ascii_lowercase();
                    if matches!(
                        key.as_str(),
                        "ncols"
                            | "nrows"
                            | "xllcorner"
                            | "yllcorner"
                            | "xllcenter"
                            | "yllcenter"
                            | "cellsize"
                            | "dx"
                            | "dy"
                            | "nodata_value"
                    ) {
                        header.insert(key, v.to_string());
                        continue;
                    }
                }
                reading_header = false;
            }
            for tok in line.split_whitespace() {
                data_tokens.push(tok);
            }
        }

        let ncols: usize = header
            .get("ncols")
            .ok_or(Error::Invalid("Esri ASCII grid missing ncols"))?
            .parse()
            .map_err(|_| Error::Invalid("Esri ASCII grid invalid ncols"))?;
        let nrows: usize = header
            .get("nrows")
            .ok_or(Error::Invalid("Esri ASCII grid missing nrows"))?
            .parse()
            .map_err(|_| Error::Invalid("Esri ASCII grid invalid nrows"))?;
        if ncols < 2 || nrows < 2 || ncols.saturating_mul(nrows) > 16_000_000 {
            return Err(Error::Invalid("Esri ASCII grid dimensions out of bounds"));
        }

        let (dx, dy) = if let Some(cs) = header.get("cellsize") {
            let v: f64 = cs
                .parse()
                .map_err(|_| Error::Invalid("Esri ASCII grid invalid cellsize"))?;
            (v, v)
        } else if let (Some(dx_s), Some(dy_s)) = (header.get("dx"), header.get("dy")) {
            (
                dx_s.parse()
                    .map_err(|_| Error::Invalid("Esri ASCII grid invalid dx"))?,
                dy_s.parse()
                    .map_err(|_| Error::Invalid("Esri ASCII grid invalid dy"))?,
            )
        } else {
            return Err(Error::Invalid("Esri ASCII grid missing cellsize"));
        };
        if !dx.is_finite() || !dy.is_finite() || dx <= 0.0 || dy <= 0.0 {
            return Err(Error::Invalid("Esri ASCII grid cellsize must be positive"));
        }

        let xllcorner = if let Some(v) = header.get("xllcorner") {
            v.parse::<f64>()
                .map_err(|_| Error::Invalid("Esri ASCII grid invalid xllcorner"))?
        } else if let Some(v) = header.get("xllcenter") {
            v.parse::<f64>()
                .map_err(|_| Error::Invalid("Esri ASCII grid invalid xllcenter"))?
                - dx * 0.5
        } else {
            return Err(Error::Invalid(
                "Esri ASCII grid missing xllcorner/xllcenter",
            ));
        };
        let yllcorner = if let Some(v) = header.get("yllcorner") {
            v.parse::<f64>()
                .map_err(|_| Error::Invalid("Esri ASCII grid invalid yllcorner"))?
        } else if let Some(v) = header.get("yllcenter") {
            v.parse::<f64>()
                .map_err(|_| Error::Invalid("Esri ASCII grid invalid yllcenter"))?
                - dy * 0.5
        } else {
            return Err(Error::Invalid(
                "Esri ASCII grid missing yllcorner/yllcenter",
            ));
        };

        if !xllcorner.is_finite() || !yllcorner.is_finite() {
            return Err(Error::Invalid("Esri ASCII grid origin must be finite"));
        }

        let nodata = match header.get("nodata_value") {
            Some(s) => Some(
                s.parse::<f64>()
                    .map_err(|_| Error::Invalid("Esri ASCII grid invalid nodata_value"))?,
            ),
            None => Some(-9999.0),
        };

        let expected = ncols * nrows;
        if data_tokens.len() != expected {
            return Err(Error::Invalid(
                "Esri ASCII grid cell count differs from ncols * nrows",
            ));
        }

        let mut values = Vec::with_capacity(expected);
        for tok in data_tokens {
            let v: f64 = tok
                .parse()
                .map_err(|_| Error::Invalid("Esri ASCII grid non-numeric cell"))?;
            let is_nodata = !v.is_finite()
                || nodata.is_some_and(|nd| (v - nd).abs() <= 1e-6 * nd.abs().max(1.0));
            values.push(if is_nodata { None } else { Some(v) });
        }

        let crs = prj_wkt
            .and_then(CrsSpec::from_prj_wkt)
            .unwrap_or_else(|| infer_raster_crs(xllcorner, yllcorner, dx, dy, ncols, nrows));

        Ok(Self {
            ncols,
            nrows,
            xllcorner,
            yllcorner,
            dx,
            dy,
            nodata,
            values,
            crs,
        })
    }

    /// Affine transform `[origin_x, pixel_w, 0, origin_y_north, 0, -pixel_h]` (GDAL GeoTransform).
    pub fn geo_transform(&self) -> [f64; 6] {
        [
            self.xllcorner,
            self.dx,
            0.0,
            self.yllcorner + self.dy * self.nrows as f64,
            0.0,
            -self.dy,
        ]
    }
}

pub(crate) fn infer_raster_crs(
    x_min: f64,
    y_min: f64,
    dx: f64,
    dy: f64,
    ncols: usize,
    nrows: usize,
) -> CrsSpec {
    let x_max = x_min + dx * ncols as f64;
    let y_max = y_min + dy * nrows as f64;
    if (-180.0..=180.0).contains(&x_min)
        && (-180.0..=180.0).contains(&x_max)
        && (-90.0..=90.0).contains(&y_min)
        && (-90.0..=90.0).contains(&y_max)
        && dx < 1.0
        && dy < 1.0
    {
        CrsSpec::Wgs84
    } else {
        CrsSpec::LocalEnu
    }
}

pub fn import_elevation(
    bytes: &[u8],
    prj_wkt: Option<&str>,
    target_cols: usize,
    target_rows: usize,
    target_width_m: f64,
    origin: Wgs84Point,
    label: &str,
) -> Result<ImportedElevationGrid> {
    let asc = AsciiGrid::parse(bytes, prj_wkt)?;
    let filled = fill_nodata_grid(&asc.values, asc.ncols, asc.nrows)?;
    let gt = asc.geo_transform();
    let (vertex_up_m, geo_aligned) = resample_raster_to_vertices(
        &filled,
        asc.ncols,
        asc.nrows,
        asc.crs,
        Some(gt),
        target_cols,
        target_rows,
        target_width_m,
        origin,
    );
    let min_e = vertex_up_m.iter().copied().fold(f64::INFINITY, f64::min);
    let max_e = vertex_up_m
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let mode = if geo_aligned {
        "georeferenced window"
    } else {
        "fit to site extent"
    };
    Ok(ImportedElevationGrid {
        format: "esri_ascii".to_string(),
        crs: asc.crs,
        cols: target_cols,
        rows: target_rows,
        vertex_up_m,
        min_elevation_m: min_e,
        max_elevation_m: max_e,
        source_width: asc.ncols,
        source_height: asc.nrows,
        summary: format!(
            "Imported {}×{} Esri ASCII DEM ({mode}, {:.1}–{:.1} m) from {label}",
            asc.ncols, asc.nrows, min_e, max_e
        ),
        source_sha256: checksum(bytes),
    })
}

pub fn import_categorical(
    bytes: &[u8],
    prj_wkt: Option<&str>,
) -> Result<ImportedCategoricalRaster> {
    let asc = AsciiGrid::parse(bytes, prj_wkt)?;
    let mut distinct = BTreeSet::new();
    let values_north_to_south: Vec<Option<i64>> = asc
        .values
        .into_iter()
        .map(|opt| {
            opt.map(|v| {
                let code = v.round() as i64;
                distinct.insert(code);
                code
            })
        })
        .collect();
    Ok(ImportedCategoricalRaster {
        format: "esri_ascii".to_string(),
        crs: asc.crs,
        cols: asc.ncols,
        rows: asc.nrows,
        cell_size_x: asc.dx,
        cell_size_y: asc.dy,
        origin_x: asc.xllcorner,
        origin_y: asc.yllcorner + asc.dy * asc.nrows as f64,
        nodata: asc.nodata.map(|v| v.round() as i64),
        values_north_to_south,
        distinct_codes: distinct.into_iter().collect(),
        source_sha256: checksum(bytes),
    })
}

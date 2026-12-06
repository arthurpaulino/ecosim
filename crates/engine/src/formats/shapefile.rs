//! Pure-Rust Esri Shapefile (`.shp` + `.dbf` + `.prj`, or `.zip` bundle) parser.
//!
//! Covers Embrapa, IBGE, SICAR/CAR, and QGIS polygon parcels, contour polylines, and survey points.
use super::contours::{ContourLine, interpolate_contours_to_grid};
use super::zip_reader::ZipArchive;
use super::{
    ImportedBoundary, ImportedElevationGrid, build_georeferenced_boundary, build_local_boundary,
};
use crate::geodesy::{CrsSpec, Wgs84Point};
use crate::{Error, Result, checksum};
use std::collections::BTreeMap;
use std::path::Path;

const SHP_FILE_CODE: i32 = 9994;

/// Raw Shapefile polygon feature `(outer_ring, holes, dbf_attributes)`.
pub type ShpPolygon = (Vec<[f64; 2]>, Vec<Vec<[f64; 2]>>, BTreeMap<String, String>);
/// Raw Shapefile polyline feature `(xyz_vertices, has_z, dbf_attributes)`.
pub type ShpPolyline = (Vec<[f64; 3]>, bool, BTreeMap<String, String>);
/// Loaded Shapefile component bytes `(shp_bytes, optional_dbf_bytes, optional_prj_wkt)`.
pub type ShapefileBundle = (Vec<u8>, Option<Vec<u8>>, Option<String>);
type MultipartGeometry = (Vec<usize>, Vec<[f64; 2]>, Option<Vec<f64>>);

/// Parsed raw Shapefile geometry collection with optional DBF attributes and CRS.
#[derive(Clone, Debug)]
pub struct ShapefileData {
    pub crs: CrsSpec,
    pub polygons: Vec<ShpPolygon>,
    pub polylines: Vec<ShpPolyline>,
    pub points: Vec<([f64; 3], bool, BTreeMap<String, String>)>,
}

impl ShapefileData {
    pub fn parse(shp: &[u8], dbf: Option<&[u8]>, prj: Option<&str>) -> Result<Self> {
        if shp.len() < 100 {
            return Err(Error::Invalid("Shapefile shorter than 100-byte header"));
        }
        if read_i32_be(shp, 0)? != SHP_FILE_CODE {
            return Err(Error::Invalid(
                "Shapefile magic code mismatch (expected 9994)",
            ));
        }
        let x_min = read_f64_le(shp, 36)?;
        let y_min = read_f64_le(shp, 44)?;
        let x_max = read_f64_le(shp, 52)?;
        let y_max = read_f64_le(shp, 60)?;

        let crs = prj
            .and_then(CrsSpec::from_prj_wkt)
            .unwrap_or_else(|| infer_vector_crs(x_min, y_min, x_max, y_max));

        let records_attr = match dbf {
            Some(bytes) => parse_dbf(bytes).unwrap_or_default(),
            None => Vec::new(),
        };

        let mut polygons = Vec::new();
        let mut polylines = Vec::new();
        let mut points = Vec::new();

        let mut offset = 100usize;
        let mut rec_idx = 0usize;
        while offset + 8 <= shp.len() {
            let _rec_num = read_i32_be(shp, offset)?;
            let content_words = read_i32_be(shp, offset + 4)?;
            if content_words < 2 {
                return Err(Error::Invalid("Shapefile record length too short"));
            }
            let content_bytes = (content_words as usize) * 2;
            let start = offset + 8;
            let end = start
                .checked_add(content_bytes)
                .ok_or(Error::Invalid("Shapefile record overflow"))?;
            if end > shp.len() {
                break;
            }
            let rec = &shp[start..end];
            let shape_type = read_i32_le(rec, 0)?;
            let attrs = records_attr.get(rec_idx).cloned().unwrap_or_default();
            rec_idx += 1;

            match shape_type {
                0 => {} // Null shape
                1 | 11 | 21 => {
                    // Point / PointZ / PointM
                    if rec.len() >= 20 {
                        let x = read_f64_le(rec, 4)?;
                        let y = read_f64_le(rec, 12)?;
                        let (z, has_z) = if shape_type == 11 && rec.len() >= 28 {
                            (read_f64_le(rec, 20)?, true)
                        } else {
                            (0.0, false)
                        };
                        points.push(([x, y, z], has_z, attrs));
                    }
                }
                3 | 13 | 23 => {
                    // PolyLine / PolyLineZ / PolyLineM
                    let (parts, xy, zs) = parse_multipart(rec, shape_type == 13)?;
                    for part_slice in split_parts(&parts, xy.len()) {
                        let mut pts = Vec::with_capacity(part_slice.len());
                        for idx in part_slice {
                            let z = zs.as_ref().and_then(|v| v.get(idx).copied()).unwrap_or(0.0);
                            pts.push([xy[idx][0], xy[idx][1], z]);
                        }
                        if pts.len() >= 2 {
                            polylines.push((pts, zs.is_some(), attrs.clone()));
                        }
                    }
                }
                5 | 15 | 25 => {
                    // Polygon / PolygonZ / PolygonM
                    let (parts, xy, _) = parse_multipart(rec, shape_type == 15)?;
                    let mut outers: Vec<Vec<[f64; 2]>> = Vec::new();
                    let mut holes: Vec<Vec<[f64; 2]>> = Vec::new();
                    for part_slice in split_parts(&parts, xy.len()) {
                        let mut ring: Vec<[f64; 2]> = part_slice.map(|idx| xy[idx]).collect();
                        if ring.len() >= 4
                            && (ring[0][0] - ring[ring.len() - 1][0]).abs() < 1e-11
                            && (ring[0][1] - ring[ring.len() - 1][1]).abs() < 1e-11
                        {
                            ring.pop();
                        }
                        if ring.len() < 3 {
                            continue;
                        }
                        // Esri Shapefile spec: clockwise signed area (< 0) = outer ring, CCW (> 0) = hole.
                        if signed_area(&ring) <= 0.0 || outers.is_empty() {
                            outers.push(ring);
                        } else {
                            holes.push(ring);
                        }
                    }
                    if let Some(best_outer) = outers
                        .into_iter()
                        .max_by(|a, b| signed_area(a).abs().total_cmp(&signed_area(b).abs()))
                    {
                        // Only keep holes that actually lie inside the selected outer ring (MultiPolygon safe).
                        let contained_holes: Vec<Vec<[f64; 2]>> = holes
                            .into_iter()
                            .filter(|h| {
                                h.first().is_some_and(|p| {
                                    super::point_in_polygon(p[0], p[1], &best_outer)
                                })
                            })
                            .collect();
                        polygons.push((best_outer, contained_holes, attrs));
                    }
                }
                _ => {} // MultiPoint / MultiPatch ignored
            }
            offset = end;
        }

        Ok(Self {
            crs,
            polygons,
            polylines,
            points,
        })
    }
}

pub fn load_bundle_from_path(path: &Path) -> Result<ShapefileBundle> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext == "zip" {
        let bytes = std::fs::read(path)?;
        return load_bundle_from_zip_bytes(&bytes);
    }
    let shp = std::fs::read(path)?;
    let dbf = std::fs::read(path.with_extension("dbf"))
        .or_else(|_| std::fs::read(path.with_extension("DBF")))
        .ok();
    let prj = std::fs::read_to_string(path.with_extension("prj"))
        .or_else(|_| std::fs::read_to_string(path.with_extension("PRJ")))
        .ok();
    Ok((shp, dbf, prj))
}

pub fn load_bundle_from_zip_bytes(bytes: &[u8]) -> Result<ShapefileBundle> {
    let zip = ZipArchive::from_bytes(bytes)?;
    let shp_name = zip
        .find_by_ext(".shp")
        .ok_or(Error::Invalid(
            "ZIP Shapefile bundle contains no .shp entry",
        ))?
        .to_string();
    let stem = shp_name[..shp_name.len() - 4].to_ascii_lowercase();
    let find_sibling = |ext: &str| -> Option<String> {
        let target = format!("{stem}{ext}");
        zip.entry_names()
            .into_iter()
            .find(|n| n.to_ascii_lowercase() == target)
            .or_else(|| zip.find_by_ext(ext))
            .map(ToString::to_string)
    };
    let shp = zip.read_entry(&shp_name)?;
    let dbf = find_sibling(".dbf").and_then(|n| zip.read_entry(&n).ok());
    let prj = find_sibling(".prj")
        .and_then(|n| zip.read_entry(&n).ok())
        .and_then(|b| String::from_utf8(b).ok());
    Ok((shp, dbf, prj))
}

pub fn import_boundary(
    shp: &[u8],
    dbf: Option<&[u8]>,
    prj: Option<&str>,
    default_origin: Wgs84Point,
    label: &str,
) -> Result<ImportedBoundary> {
    let data = ShapefileData::parse(shp, dbf, prj)?;
    let (outer, holes, attrs) = data
        .polygons
        .into_iter()
        .max_by(|(a, _, _), (b, _, _)| signed_area(a).abs().total_cmp(&signed_area(b).abs()))
        .ok_or(Error::Invalid("Shapefile contains no Polygon features"))?;
    let name = pick_feature_name(&attrs);
    let digest = checksum(shp);
    match data.crs {
        CrsSpec::LocalEnu => build_local_boundary(
            "shapefile",
            name,
            outer,
            holes,
            default_origin,
            label,
            digest,
        ),
        crs => {
            let mut wgs_outer = Vec::with_capacity(outer.len());
            for [x, y] in outer {
                if let Some(pt) = crs.to_wgs84(x, y)? {
                    wgs_outer.push(pt);
                }
            }
            let mut wgs_holes = Vec::with_capacity(holes.len());
            for hole in holes {
                let mut h = Vec::with_capacity(hole.len());
                for [x, y] in hole {
                    if let Some(pt) = crs.to_wgs84(x, y)? {
                        h.push(pt);
                    }
                }
                if h.len() >= 3 {
                    wgs_holes.push(h);
                }
            }
            build_georeferenced_boundary(
                "shapefile",
                crs,
                name,
                wgs_outer,
                wgs_holes,
                label,
                digest,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn import_contour_elevation(
    shp: &[u8],
    dbf: Option<&[u8]>,
    prj: Option<&str>,
    target_cols: usize,
    target_rows: usize,
    target_width_m: f64,
    origin: Wgs84Point,
    label: &str,
) -> Result<ImportedElevationGrid> {
    let data = ShapefileData::parse(shp, dbf, prj)?;
    let mut contours = Vec::new();
    for (pts, has_z, attrs) in &data.polylines {
        let attr_elev = extract_elevation_attr(attrs);
        let valid_zs: Vec<f64> = if *has_z {
            pts.iter()
                .map(|p| p[2])
                .filter(|z| z.is_finite() && *z > -1.0e38)
                .collect()
        } else {
            Vec::new()
        };
        let elev = if !valid_zs.is_empty() {
            valid_zs.iter().sum::<f64>() / valid_zs.len() as f64
        } else if let Some(e) = attr_elev {
            e
        } else {
            continue;
        };
        contours.push(ContourLine {
            points: pts.iter().map(|p| [p[0], p[1]]).collect(),
            elevation_m: elev,
        });
    }
    if contours.is_empty() {
        for (pt, has_z, attrs) in &data.points {
            let elev = if *has_z && pt[2].is_finite() && pt[2] > -1.0e38 {
                Some(pt[2])
            } else {
                extract_elevation_attr(attrs)
            };
            if let Some(e) = elev {
                contours.push(ContourLine {
                    points: vec![[pt[0], pt[1]]],
                    elevation_m: e,
                });
            }
        }
    }
    if contours.is_empty() {
        return Err(Error::Invalid(
            "Shapefile has no elevation contours (PolyLineZ/PointZ or DBF ELEV/COTA/Z attribute)",
        ));
    }
    interpolate_contours_to_grid(
        "shapefile_contours",
        data.crs,
        &contours,
        target_cols,
        target_rows,
        target_width_m,
        origin,
        label,
        checksum(shp),
    )
}

fn parse_multipart(rec: &[u8], has_z: bool) -> Result<MultipartGeometry> {
    if rec.len() < 44 {
        return Err(Error::Invalid("Shapefile multipart record truncated"));
    }
    let num_parts_i32 = read_i32_le(rec, 36)?;
    let num_points_i32 = read_i32_le(rec, 40)?;
    if num_parts_i32 <= 0 || num_points_i32 <= 0 || num_points_i32 > 5_000_000 {
        return Err(Error::Invalid("Shapefile multipart counts invalid"));
    }
    let num_parts = num_parts_i32 as usize;
    let num_points = num_points_i32 as usize;
    let parts_end = num_parts
        .checked_mul(4)
        .and_then(|n| 44usize.checked_add(n))
        .ok_or(Error::Invalid("Shapefile multipart parts overflow"))?;
    let points_end = num_points
        .checked_mul(16)
        .and_then(|n| parts_end.checked_add(n))
        .ok_or(Error::Invalid("Shapefile multipart points overflow"))?;
    if points_end > rec.len() {
        return Err(Error::Invalid("Shapefile multipart coordinates truncated"));
    }
    let mut parts = Vec::with_capacity(num_parts);
    for i in 0..num_parts {
        let p = read_i32_le(rec, 44 + i * 4)?;
        if p < 0 {
            return Err(Error::Invalid("Shapefile negative part index"));
        }
        parts.push(p as usize);
    }
    let mut xy = Vec::with_capacity(num_points);
    for i in 0..num_points {
        let base = parts_end + i * 16;
        xy.push([read_f64_le(rec, base)?, read_f64_le(rec, base + 8)?]);
    }
    let zs = if has_z {
        let z_array_start = points_end + 16; // skip zmin, zmax
        let z_array_end = z_array_start + num_points * 8;
        if z_array_end <= rec.len() {
            let mut out = Vec::with_capacity(num_points);
            for i in 0..num_points {
                out.push(read_f64_le(rec, z_array_start + i * 8)?);
            }
            Some(out)
        } else {
            None
        }
    } else {
        None
    };
    Ok((parts, xy, zs))
}

fn split_parts(parts: &[usize], total_points: usize) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::with_capacity(parts.len());
    for i in 0..parts.len() {
        let start = parts[i].min(total_points);
        let end = parts
            .get(i + 1)
            .copied()
            .unwrap_or(total_points)
            .min(total_points);
        if end > start {
            ranges.push(start..end);
        }
    }
    ranges
}

fn signed_area(ring: &[[f64; 2]]) -> f64 {
    let mut sum = 0.0;
    for i in 0..ring.len() {
        let j = (i + 1) % ring.len();
        sum += ring[i][0] * ring[j][1] - ring[j][0] * ring[i][1];
    }
    0.5 * sum
}

fn infer_vector_crs(x_min: f64, y_min: f64, x_max: f64, y_max: f64) -> CrsSpec {
    let in_deg_range = (-180.0..=180.0).contains(&x_min)
        && (-180.0..=180.0).contains(&x_max)
        && (-90.0..=90.0).contains(&y_min)
        && (-90.0..=90.0).contains(&y_max);
    // Avoid classifying small local metric grids like (0..50 m, 0..40 m) as > 200 km geographic polygons.
    let looks_local_metric =
        x_min >= -1.0 && y_min >= -1.0 && (x_max - x_min) >= 2.0 && (y_max - y_min) >= 2.0;
    if in_deg_range && !looks_local_metric {
        CrsSpec::Wgs84
    } else {
        CrsSpec::LocalEnu
    }
}

/// Minimal dBASE III/IV `.dbf` attribute reader (reads field names and trimmed string values).
pub fn parse_dbf(bytes: &[u8]) -> Result<Vec<BTreeMap<String, String>>> {
    if bytes.len() < 32 {
        return Err(Error::Invalid("DBF header too short"));
    }
    let num_records = read_u32_le(bytes, 4)? as usize;
    let header_len = read_u16_le(bytes, 8)? as usize;
    let record_len = read_u16_le(bytes, 10)? as usize;
    if header_len < 32 || record_len < 2 || header_len > bytes.len() {
        return Err(Error::Invalid("DBF invalid header or record dimensions"));
    }
    let mut fields: Vec<(String, usize)> = Vec::new();
    let mut cursor = 32usize;
    while cursor + 32 <= header_len {
        if bytes[cursor] == 0x0D {
            break;
        }
        let raw_name = &bytes[cursor..cursor + 11];
        let name_end = raw_name.iter().position(|&b| b == 0).unwrap_or(11);
        let name = String::from_utf8_lossy(&raw_name[..name_end])
            .trim()
            .to_ascii_lowercase();
        let field_len = bytes[cursor + 16] as usize;
        if field_len > 0 {
            fields.push((name, field_len));
        }
        cursor += 32;
    }

    let mut rows = Vec::with_capacity(num_records.min(100_000));
    let mut rec_off = header_len;
    for _ in 0..num_records {
        if rec_off + record_len > bytes.len() {
            break;
        }
        let rec = &bytes[rec_off..rec_off + record_len];
        rec_off += record_len;
        if rec[0] == b'*' {
            // Preserve 1:1 row index alignment with .shp records for deleted DBF entries.
            rows.push(BTreeMap::new());
            continue;
        }
        let mut map = BTreeMap::new();
        let mut f_off = 1usize;
        for (name, len) in &fields {
            if f_off + len > rec.len() {
                break;
            }
            let val = String::from_utf8_lossy(&rec[f_off..f_off + len])
                .trim()
                .to_string();
            map.insert(name.clone(), val);
            f_off += len;
        }
        rows.push(map);
    }
    Ok(rows)
}

fn pick_feature_name(attrs: &BTreeMap<String, String>) -> Option<String> {
    for key in [
        "name",
        "nome",
        "nom_tema",
        "cod_imovel",
        "parcel",
        "id",
        "title",
    ] {
        if let Some(v) = attrs.get(key)
            && !v.is_empty()
        {
            return Some(v.clone());
        }
    }
    None
}

pub(crate) fn extract_elevation_attr(attrs: &BTreeMap<String, String>) -> Option<f64> {
    for key in [
        "elev",
        "elevation",
        "cota",
        "contour",
        "z",
        "alt",
        "altitude",
        "height",
        "h",
        "level",
        "elev_m",
        "cota_m",
    ] {
        if let Some(raw) = attrs.get(key)
            && let Ok(v) = raw.replace(',', ".").parse::<f64>()
            && v.is_finite()
        {
            return Some(v);
        }
    }
    None
}

fn read_u16_le(b: &[u8], off: usize) -> Result<u16> {
    let s: [u8; 2] = b
        .get(off..off + 2)
        .ok_or(Error::Invalid("truncated u16"))?
        .try_into()
        .unwrap();
    Ok(u16::from_le_bytes(s))
}

fn read_u32_le(b: &[u8], off: usize) -> Result<u32> {
    let s: [u8; 4] = b
        .get(off..off + 4)
        .ok_or(Error::Invalid("truncated u32"))?
        .try_into()
        .unwrap();
    Ok(u32::from_le_bytes(s))
}

fn read_i32_le(b: &[u8], off: usize) -> Result<i32> {
    let s: [u8; 4] = b
        .get(off..off + 4)
        .ok_or(Error::Invalid("truncated i32"))?
        .try_into()
        .unwrap();
    Ok(i32::from_le_bytes(s))
}

fn read_i32_be(b: &[u8], off: usize) -> Result<i32> {
    let s: [u8; 4] = b
        .get(off..off + 4)
        .ok_or(Error::Invalid("truncated i32 BE"))?
        .try_into()
        .unwrap();
    Ok(i32::from_be_bytes(s))
}

fn read_f64_le(b: &[u8], off: usize) -> Result<f64> {
    let s: [u8; 8] = b
        .get(off..off + 8)
        .ok_or(Error::Invalid("truncated f64"))?
        .try_into()
        .unwrap();
    Ok(f64::from_le_bytes(s))
}

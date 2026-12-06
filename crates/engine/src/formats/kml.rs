//! KML and KMZ (Google Earth / SICAR CAR) parcel boundary and placemark parser.
use super::{ImportedBoundary, build_georeferenced_boundary, zip_reader::ZipArchive};
use crate::geodesy::{CrsSpec, Wgs84Point};
use crate::{Error, Result, checksum};

/// Parsed KML document geometry.
#[derive(Clone, Debug)]
pub struct KmlDocument {
    pub name: Option<String>,
    pub polygons: Vec<(Vec<Wgs84Point>, Vec<Vec<Wgs84Point>>)>,
    pub points: Vec<(Option<String>, Wgs84Point, Option<f64>)>,
}

pub fn parse_kml(xml: &str) -> Result<KmlDocument> {
    let name = extract_first_tag_text(xml, "name");
    let mut polygons = Vec::new();
    for poly_block in extract_all_blocks(xml, "Polygon") {
        let Some(outer_block) = extract_first_block(poly_block, "outerBoundaryIs") else {
            continue;
        };
        let Some(coords_text) = extract_first_tag_text(outer_block, "coordinates") else {
            continue;
        };
        let outer = parse_kml_coordinates(&coords_text)?;
        if outer.len() < 3 {
            continue;
        }
        let mut holes = Vec::new();
        for inner_block in extract_all_blocks(poly_block, "innerBoundaryIs") {
            if let Some(h_coords) = extract_first_tag_text(inner_block, "coordinates")
                && let Ok(ring) = parse_kml_coordinates(&h_coords)
                && ring.len() >= 3
            {
                holes.push(ring);
            }
        }
        polygons.push((outer, holes));
    }

    // Fallback: LinearRing directly inside Placemark if not wrapped in Polygon
    if polygons.is_empty() {
        for ring_block in extract_all_blocks(xml, "LinearRing") {
            if let Some(coords_text) = extract_first_tag_text(ring_block, "coordinates")
                && let Ok(ring) = parse_kml_coordinates(&coords_text)
                && ring.len() >= 3
            {
                polygons.push((ring, Vec::new()));
            }
        }
    }

    let mut points = Vec::new();
    for pm in extract_all_blocks(xml, "Placemark") {
        if let Some(pt_block) = extract_first_block(pm, "Point")
            && let Some(coords_text) = extract_first_tag_text(pt_block, "coordinates")
        {
            let pm_name = extract_first_tag_text(pm, "name");
            for (pt, alt) in parse_kml_coordinates_with_alt(&coords_text)? {
                points.push((pm_name.clone(), pt, alt));
            }
        }
    }

    Ok(KmlDocument {
        name,
        polygons,
        points,
    })
}

pub fn import_kml_boundary(bytes: &[u8], label: &str) -> Result<ImportedBoundary> {
    let xml = std::str::from_utf8(bytes)
        .map_err(|_| Error::Invalid("KML file is not valid UTF-8"))?
        .trim_start_matches('\u{feff}');
    let doc = parse_kml(xml)?;
    let (outer, holes) = doc
        .polygons
        .into_iter()
        .max_by(|(a, _), (b, _)| ring_deg_area(a).total_cmp(&ring_deg_area(b)))
        .ok_or(Error::Invalid(
            "KML contains no valid Polygon with >= 3 vertices",
        ))?;
    build_georeferenced_boundary(
        "kml",
        CrsSpec::Wgs84,
        doc.name,
        outer,
        holes,
        label,
        checksum(bytes),
    )
}

pub fn import_kmz_boundary(bytes: &[u8], label: &str) -> Result<ImportedBoundary> {
    let zip = ZipArchive::from_bytes(bytes)?;
    let kml_name = zip
        .entry_names()
        .into_iter()
        .find(|n| n.eq_ignore_ascii_case("doc.kml"))
        .or_else(|| zip.find_by_ext(".kml"))
        .ok_or(Error::Invalid("KMZ archive contains no .kml entry"))?
        .to_string();
    let kml_bytes = zip.read_entry(&kml_name)?;
    let xml = std::str::from_utf8(&kml_bytes)
        .map_err(|_| Error::Invalid("KMZ inner KML is not valid UTF-8"))?
        .trim_start_matches('\u{feff}');
    let doc = parse_kml(xml)?;
    let (outer, holes) = doc
        .polygons
        .into_iter()
        .max_by(|(a, _), (b, _)| ring_deg_area(a).total_cmp(&ring_deg_area(b)))
        .ok_or(Error::Invalid(
            "KMZ contains no valid Polygon with >= 3 vertices",
        ))?;
    build_georeferenced_boundary(
        "kmz",
        CrsSpec::Wgs84,
        doc.name,
        outer,
        holes,
        label,
        checksum(bytes),
    )
}

fn ring_deg_area(ring: &[Wgs84Point]) -> f64 {
    let mut sum = 0.0;
    for i in 0..ring.len() {
        let j = (i + 1) % ring.len();
        sum += ring[i].longitude_deg * ring[j].latitude_deg
            - ring[j].longitude_deg * ring[i].latitude_deg;
    }
    (0.5 * sum).abs()
}

fn parse_kml_coordinates(raw: &str) -> Result<Vec<Wgs84Point>> {
    let mut pts: Vec<Wgs84Point> = parse_kml_coordinates_with_alt(raw)?
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    if pts.len() >= 4
        && (pts[0].latitude_deg - pts[pts.len() - 1].latitude_deg).abs() < 1e-9
        && (pts[0].longitude_deg - pts[pts.len() - 1].longitude_deg).abs() < 1e-9
    {
        pts.pop();
    }
    Ok(pts)
}

fn parse_kml_coordinates_with_alt(raw: &str) -> Result<Vec<(Wgs84Point, Option<f64>)>> {
    // Normalize whitespace adjacent to commas so both `lon,lat,alt` and `lon, lat, alt` parse cleanly.
    let cleaned = strip_cdata(raw);
    let mut normalized = String::with_capacity(cleaned.len());
    let chars: Vec<char> = cleaned.chars().collect();
    let mut idx = 0;
    while idx < chars.len() {
        let c = chars[idx];
        if c == ',' {
            while normalized.ends_with([' ', '\t']) {
                normalized.pop();
            }
            normalized.push(',');
            idx += 1;
            while idx < chars.len() && matches!(chars[idx], ' ' | '\t') {
                idx += 1;
            }
        } else {
            normalized.push(c);
            idx += 1;
        }
    }
    let mut out = Vec::new();
    for token in normalized.split_whitespace() {
        let parts: Vec<&str> = token.split(',').collect();
        if parts.len() < 2 {
            continue;
        }
        let lon: f64 = parts[0]
            .trim()
            .parse()
            .map_err(|_| Error::Invalid("KML invalid longitude"))?;
        let lat: f64 = parts[1]
            .trim()
            .parse()
            .map_err(|_| Error::Invalid("KML invalid latitude"))?;
        let alt = parts
            .get(2)
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite());
        let pt = Wgs84Point {
            latitude_deg: lat,
            longitude_deg: lon,
        };
        pt.validate()?;
        out.push((pt, alt));
    }
    Ok(out)
}

fn strip_cdata(raw: &str) -> &str {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix("<![CDATA[")
        && let Some(inner) = rest.strip_suffix("]]>")
    {
        return inner.trim();
    }
    s
}

/// Extract inner text of the first XML element matching local tag name (case-insensitive, namespace-agnostic).
fn extract_first_tag_text(xml: &str, local_tag: &str) -> Option<String> {
    extract_first_block(xml, local_tag).map(|s| strip_cdata(s).trim().to_string())
}

fn extract_first_block<'a>(xml: &'a str, local_tag: &str) -> Option<&'a str> {
    extract_all_blocks(xml, local_tag).into_iter().next()
}

/// Extract inner slices of all non-nested XML blocks matching `local_tag` (ignores namespace prefix).
fn extract_all_blocks<'a>(xml: &'a str, local_tag: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let target = local_tag.to_ascii_lowercase();
    let bytes = xml.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let Some(rel_lt) = xml[i..].find('<') else {
            break;
        };
        let tag_start = i + rel_lt;
        let Some(rel_gt) = xml[tag_start..].find('>') else {
            break;
        };
        let tag_end = tag_start + rel_gt;
        let header = xml[tag_start + 1..tag_end].trim();
        i = tag_end + 1;
        if header.starts_with('/')
            || header.starts_with('!')
            || header.starts_with('?')
            || header.ends_with('/')
        {
            continue;
        }
        let raw_name = header.split_whitespace().next().unwrap_or("");
        let local = raw_name.rsplit(':').next().unwrap_or(raw_name);
        if !local.eq_ignore_ascii_case(&target) {
            continue;
        }
        // Scan forward for matching closing tag accounting for nesting of the same local tag.
        let content_start = i;
        let mut depth = 1usize;
        let mut scan = i;
        while scan < bytes.len() {
            let Some(next_lt) = xml[scan..].find('<') else {
                break;
            };
            let s_pos = scan + next_lt;
            let Some(next_gt) = xml[s_pos..].find('>') else {
                break;
            };
            let e_pos = s_pos + next_gt;
            let h = xml[s_pos + 1..e_pos].trim();
            if let Some(close_name) = h.strip_prefix('/') {
                let c_local = close_name
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .rsplit(':')
                    .next()
                    .unwrap_or("");
                if c_local.eq_ignore_ascii_case(&target) {
                    depth -= 1;
                    if depth == 0 {
                        out.push(&xml[content_start..s_pos]);
                        i = e_pos + 1;
                        break;
                    }
                }
            } else if !h.starts_with('!') && !h.starts_with('?') && !h.ends_with('/') {
                let o_local = h
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .rsplit(':')
                    .next()
                    .unwrap_or("");
                if o_local.eq_ignore_ascii_case(&target) {
                    depth += 1;
                }
            }
            scan = e_pos + 1;
        }
    }
    out
}

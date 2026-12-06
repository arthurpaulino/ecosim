//! Topographic contour line (*curvas de nível*) importers for GeoJSON and ASCII DXF,
//! plus smooth terrain vertex-grid interpolation (densified IDW + constrained Laplacian relaxation).
use super::ImportedElevationGrid;
use crate::geodesy::{CrsSpec, Wgs84Point};
use crate::{Error, Result, checksum};
use serde_json::Value;

/// Single contour line or elevation spot sample in its source CRS.
#[derive(Clone, Debug)]
pub struct ContourLine {
    pub points: Vec<[f64; 2]>,
    pub elevation_m: f64,
}

/// Parse GeoJSON `LineString`, `MultiLineString`, `Point`, `Feature`, or `FeatureCollection` contours.
pub fn parse_geojson_contours(bytes: &[u8]) -> Result<Vec<ContourLine>> {
    let root: Value = serde_json::from_slice(bytes)?;
    let mut out = Vec::new();
    collect_geojson_contours(&root, None, &mut out);
    if out.is_empty() {
        return Err(Error::Invalid(
            "GeoJSON contains no contour LineStrings/Points with elevation (3D Z or elev/cota property)",
        ));
    }
    Ok(out)
}

fn collect_geojson_contours(node: &Value, prop_elev: Option<f64>, out: &mut Vec<ContourLine>) {
    let Some(obj) = node.as_object() else {
        return;
    };
    let kind = obj.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "FeatureCollection" => {
            if let Some(features) = obj.get("features").and_then(Value::as_array) {
                for f in features {
                    collect_geojson_contours(f, None, out);
                }
            }
        }
        "Feature" => {
            let elev = obj.get("properties").and_then(extract_json_elevation);
            if let Some(geom) = obj.get("geometry") {
                collect_geojson_contours(geom, elev.or(prop_elev), out);
            }
        }
        "LineString" => {
            if let Some(coords) = obj.get("coordinates").and_then(Value::as_array) {
                push_coord_line(coords, prop_elev, out);
            }
        }
        "MultiLineString" => {
            if let Some(lines) = obj.get("coordinates").and_then(Value::as_array) {
                for line in lines {
                    if let Some(coords) = line.as_array() {
                        push_coord_line(coords, prop_elev, out);
                    }
                }
            }
        }
        "Point" => {
            if let Some(c) = obj.get("coordinates").and_then(Value::as_array)
                && c.len() >= 2
                && let (Some(x), Some(y)) = (c[0].as_f64(), c[1].as_f64())
                && let Some(z) = c.get(2).and_then(Value::as_f64).or(prop_elev)
            {
                out.push(ContourLine {
                    points: vec![[x, y]],
                    elevation_m: z,
                });
            }
        }
        _ => {}
    }
}

fn push_coord_line(coords: &[Value], prop_elev: Option<f64>, out: &mut Vec<ContourLine>) {
    let mut pts = Vec::with_capacity(coords.len());
    let mut z_sum = 0.0;
    let mut z_cnt = 0usize;
    for item in coords {
        let Some(arr) = item.as_array() else {
            continue;
        };
        if arr.len() < 2 {
            continue;
        }
        let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64()) else {
            continue;
        };
        pts.push([x, y]);
        if let Some(z) = arr.get(2).and_then(Value::as_f64)
            && z.is_finite()
        {
            z_sum += z;
            z_cnt += 1;
        }
    }
    if pts.is_empty() {
        return;
    }
    let elev = if z_cnt > 0 {
        z_sum / z_cnt as f64
    } else if let Some(e) = prop_elev {
        e
    } else {
        return;
    };
    out.push(ContourLine {
        points: pts,
        elevation_m: elev,
    });
}

fn extract_json_elevation(props: &Value) -> Option<f64> {
    let obj = props.as_object()?;
    for (k, v) in obj {
        let low = k.to_ascii_lowercase();
        if matches!(
            low.as_str(),
            "elev"
                | "elevation"
                | "cota"
                | "contour"
                | "z"
                | "alt"
                | "altitude"
                | "height"
                | "h"
                | "level"
                | "elev_m"
                | "cota_m"
        ) {
            if let Some(n) = v.as_f64()
                && n.is_finite()
            {
                return Some(n);
            }
            if let Some(s) = v.as_str()
                && let Ok(n) = s.trim().replace(',', ".").parse::<f64>()
                && n.is_finite()
            {
                return Some(n);
            }
        }
    }
    None
}

/// Parse ASCII DXF `ENTITIES` section (`LWPOLYLINE`, `POLYLINE`/`VERTEX`, `LINE`, `3DFACE`, `POINT`).
pub fn parse_dxf_contours(bytes: &[u8]) -> Result<Vec<ContourLine>> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::Invalid("DXF file must be ASCII/UTF-8 (binary DXF unsupported)"))?
        .trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    if lines.len() < 4 {
        return Err(Error::Invalid("DXF file too short"));
    }

    let mut pairs: Vec<(i32, &str)> = Vec::with_capacity(lines.len() / 2);
    let mut i = 0;
    while i + 1 < lines.len() {
        if let Ok(code) = lines[i].parse::<i32>() {
            pairs.push((code, lines[i + 1]));
            i += 2;
        } else {
            i += 1;
        }
    }

    let mut out = Vec::new();
    let mut in_entities = false;
    let mut idx = 0usize;

    while idx < pairs.len() {
        let (code, val) = pairs[idx];
        if code == 0 && val.eq_ignore_ascii_case("SECTION") {
            if idx + 1 < pairs.len()
                && pairs[idx + 1].0 == 2
                && pairs[idx + 1].1.eq_ignore_ascii_case("ENTITIES")
            {
                in_entities = true;
                idx += 2;
                continue;
            }
        } else if code == 0 && val.eq_ignore_ascii_case("ENDSEC") {
            in_entities = false;
            idx += 1;
            continue;
        }
        if !in_entities {
            idx += 1;
            continue;
        }
        if code != 0 {
            idx += 1;
            continue;
        }

        let entity = val.to_ascii_uppercase();
        idx += 1;
        match entity.as_str() {
            "LWPOLYLINE" => {
                let mut elev = None;
                let mut pts: Vec<[f64; 2]> = Vec::new();
                let mut cur_x: Option<f64> = None;
                while idx < pairs.len() && pairs[idx].0 != 0 {
                    let (c, v) = pairs[idx];
                    match c {
                        38 => elev = v.parse::<f64>().ok(),
                        10 => cur_x = v.parse::<f64>().ok(),
                        20 => {
                            if let (Some(x), Ok(y)) = (cur_x.take(), v.parse::<f64>()) {
                                pts.push([x, y]);
                            }
                        }
                        _ => {}
                    }
                    idx += 1;
                }
                if let Some(z) = elev
                    && pts.len() >= 2
                {
                    out.push(ContourLine {
                        points: pts,
                        elevation_m: z,
                    });
                }
            }
            "POLYLINE" => {
                let mut default_z = 0.0;
                let mut has_default_z = false;
                while idx < pairs.len() && pairs[idx].0 != 0 {
                    if pairs[idx].0 == 30
                        && let Ok(z) = pairs[idx].1.parse::<f64>()
                    {
                        default_z = z;
                        has_default_z = true;
                    }
                    idx += 1;
                }
                let mut pts = Vec::new();
                let mut z_sum = 0.0;
                let mut z_cnt = 0usize;
                while idx < pairs.len() {
                    if pairs[idx].0 == 0 && pairs[idx].1.eq_ignore_ascii_case("VERTEX") {
                        idx += 1;
                        let (mut vx, mut vy, mut vz) = (None, None, None);
                        while idx < pairs.len() && pairs[idx].0 != 0 {
                            match pairs[idx].0 {
                                10 => vx = pairs[idx].1.parse::<f64>().ok(),
                                20 => vy = pairs[idx].1.parse::<f64>().ok(),
                                30 => vz = pairs[idx].1.parse::<f64>().ok(),
                                _ => {}
                            }
                            idx += 1;
                        }
                        if let (Some(x), Some(y)) = (vx, vy) {
                            pts.push([x, y]);
                            if let Some(z) = vz {
                                z_sum += z;
                                z_cnt += 1;
                            }
                        }
                    } else if pairs[idx].0 == 0 && pairs[idx].1.eq_ignore_ascii_case("SEQEND") {
                        idx += 1;
                        break;
                    } else {
                        break;
                    }
                }
                let z = if z_cnt > 0 {
                    Some(z_sum / z_cnt as f64)
                } else if has_default_z {
                    Some(default_z)
                } else {
                    None
                };
                if let Some(elev) = z
                    && pts.len() >= 2
                {
                    out.push(ContourLine {
                        points: pts,
                        elevation_m: elev,
                    });
                }
            }
            "LINE" => {
                let (mut x1, mut y1, mut z1) = (None, None, None);
                let (mut x2, mut y2, mut z2) = (None, None, None);
                while idx < pairs.len() && pairs[idx].0 != 0 {
                    match pairs[idx].0 {
                        10 => x1 = pairs[idx].1.parse::<f64>().ok(),
                        20 => y1 = pairs[idx].1.parse::<f64>().ok(),
                        30 => z1 = pairs[idx].1.parse::<f64>().ok(),
                        11 => x2 = pairs[idx].1.parse::<f64>().ok(),
                        21 => y2 = pairs[idx].1.parse::<f64>().ok(),
                        31 => z2 = pairs[idx].1.parse::<f64>().ok(),
                        _ => {}
                    }
                    idx += 1;
                }
                if let (Some(a), Some(b), Some(c), Some(d)) = (x1, y1, x2, y2) {
                    let elev = match (z1, z2) {
                        (Some(p), Some(q)) => Some(0.5 * (p + q)),
                        (Some(p), None) | (None, Some(p)) => Some(p),
                        (None, None) => None,
                    };
                    if let Some(z) = elev {
                        out.push(ContourLine {
                            points: vec![[a, b], [c, d]],
                            elevation_m: z,
                        });
                    }
                }
            }
            "3DFACE" => {
                let mut xs = [None; 4];
                let mut ys = [None; 4];
                let mut zs = [None; 4];
                while idx < pairs.len() && pairs[idx].0 != 0 {
                    let (c, v) = pairs[idx];
                    if (10..=13).contains(&c) {
                        xs[(c - 10) as usize] = v.parse::<f64>().ok();
                    } else if (20..=23).contains(&c) {
                        ys[(c - 20) as usize] = v.parse::<f64>().ok();
                    } else if (30..=33).contains(&c) {
                        zs[(c - 30) as usize] = v.parse::<f64>().ok();
                    }
                    idx += 1;
                }
                for k in 0..4 {
                    if let (Some(x), Some(y), Some(z)) = (xs[k], ys[k], zs[k]) {
                        out.push(ContourLine {
                            points: vec![[x, y]],
                            elevation_m: z,
                        });
                    }
                }
            }
            "POINT" => {
                let (mut x, mut y, mut z) = (None, None, None);
                while idx < pairs.len() && pairs[idx].0 != 0 {
                    match pairs[idx].0 {
                        10 => x = pairs[idx].1.parse::<f64>().ok(),
                        20 => y = pairs[idx].1.parse::<f64>().ok(),
                        30 => z = pairs[idx].1.parse::<f64>().ok(),
                        _ => {}
                    }
                    idx += 1;
                }
                if let (Some(a), Some(b), Some(c)) = (x, y, z) {
                    out.push(ContourLine {
                        points: vec![[a, b]],
                        elevation_m: c,
                    });
                }
            }
            _ => {
                while idx < pairs.len() && pairs[idx].0 != 0 {
                    idx += 1;
                }
            }
        }
    }

    if out.is_empty() {
        return Err(Error::Invalid(
            "DXF ENTITIES section contains no 3D/elevated LWPOLYLINE, POLYLINE, LINE, 3DFACE, or POINT entities",
        ));
    }
    Ok(out)
}

pub fn import_geojson_contours(
    bytes: &[u8],
    target_cols: usize,
    target_rows: usize,
    target_width_m: f64,
    origin: Wgs84Point,
    label: &str,
) -> Result<ImportedElevationGrid> {
    let contours = parse_geojson_contours(bytes)?;
    let crs = infer_contour_crs(&contours);
    interpolate_contours_to_grid(
        "geojson_contours",
        crs,
        &contours,
        target_cols,
        target_rows,
        target_width_m,
        origin,
        label,
        checksum(bytes),
    )
}

pub fn import_dxf_contours(
    bytes: &[u8],
    target_cols: usize,
    target_rows: usize,
    target_width_m: f64,
    origin: Wgs84Point,
    label: &str,
) -> Result<ImportedElevationGrid> {
    let contours = parse_dxf_contours(bytes)?;
    interpolate_contours_to_grid(
        "dxf_contours",
        CrsSpec::LocalEnu,
        &contours,
        target_cols,
        target_rows,
        target_width_m,
        origin,
        label,
        checksum(bytes),
    )
}

fn infer_contour_crs(contours: &[ContourLine]) -> CrsSpec {
    let mut all_wgs = true;
    for c in contours {
        for &[x, y] in &c.points {
            if !(-180.0..=180.0).contains(&x) || !(-90.0..=90.0).contains(&y) {
                all_wgs = false;
                break;
            }
        }
    }
    if all_wgs {
        CrsSpec::Wgs84
    } else {
        CrsSpec::LocalEnu
    }
}

/// Interpolate topographic contour polylines/points onto EcoSim's `(cols + 1) x (rows + 1)`
/// south-to-north terrain vertex grid via segment-densified IDW + constrained Laplacian relaxation.
#[allow(clippy::too_many_arguments)]
pub fn interpolate_contours_to_grid(
    format: &str,
    crs: CrsSpec,
    contours: &[ContourLine],
    target_cols: usize,
    target_rows: usize,
    target_width_m: f64,
    origin: Wgs84Point,
    label: &str,
    source_sha256: String,
) -> Result<ImportedElevationGrid> {
    if contours.is_empty() || target_cols == 0 || target_rows == 0 || target_width_m <= 0.0 {
        return Err(Error::Invalid("invalid contour or grid parameters"));
    }

    let site_w = target_cols as f64 * target_width_m;
    let site_h = target_rows as f64 * target_width_m;

    // 1. Project contours into metric coordinates (either plot ENU from origin or raw local coords).
    let mut projected_lines: Vec<(Vec<[f64; 2]>, f64)> = Vec::with_capacity(contours.len());
    for line in contours {
        let mut pts = Vec::with_capacity(line.points.len());
        for &[x, y] in &line.points {
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            let en = match crs {
                CrsSpec::LocalEnu => [x, y],
                _ => {
                    if let Some(wgs) = crs.to_wgs84(x, y)? {
                        let [e, n] = wgs.east_north_from(origin)?;
                        [e.0, n.0]
                    } else {
                        [x, y]
                    }
                }
            };
            pts.push(en);
        }
        if !pts.is_empty() && line.elevation_m.is_finite() {
            projected_lines.push((pts, line.elevation_m));
        }
    }
    if projected_lines.is_empty() {
        return Err(Error::Invalid("no valid projected contour points"));
    }

    let (mut min_x, mut min_y, mut max_x, mut max_y) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for (pts, _) in &projected_lines {
        for &[x, y] in pts {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }

    // Check whether projected georeferenced contours naturally overlap the plot centred at origin.
    let half_w = 0.5 * site_w;
    let half_h = 0.5 * site_h;
    let geo_overlaps = crs != CrsSpec::LocalEnu
        && max_x >= -half_w
        && min_x <= half_w
        && max_y >= -half_h
        && min_y <= half_h;

    let mut local_lines: Vec<(Vec<[f64; 2]>, f64)> = Vec::with_capacity(projected_lines.len());
    if geo_overlaps {
        // Keep only contour features overlapping a generous margin around the plot so regional
        // contour datasets don't starve local resolution or bias IDW.
        let margin = site_w.max(site_h).max(25.0);
        let lo_x = -margin;
        let hi_x = site_w + margin;
        let lo_y = -margin;
        let hi_y = site_h + margin;
        for (pts, z) in projected_lines {
            let shifted: Vec<[f64; 2]> = pts
                .into_iter()
                .map(|[x, y]| [x + half_w, y + half_h])
                .collect();
            let touches_window = shifted
                .iter()
                .any(|&[x, y]| x >= lo_x && x <= hi_x && y >= lo_y && y <= hi_y);
            if touches_window {
                local_lines.push((shifted, z));
            }
        }
        if local_lines.is_empty() {
            return Err(Error::Invalid(
                "georeferenced contour features do not intersect the target plot window",
            ));
        }
    } else {
        let span_x = (max_x - min_x).max(1e-6);
        let span_y = (max_y - min_y).max(1e-6);
        for (pts, z) in projected_lines {
            local_lines.push((
                pts.into_iter()
                    .map(|[x, y]| [(x - min_x) / span_x * site_w, (y - min_y) / span_y * site_h])
                    .collect(),
                z,
            ));
        }
    }

    // 2. Densify contour segments into discrete sample points (spacing ~0.5 * cell_size, capped).
    let step = (0.5 * target_width_m).max(site_w.max(site_h) / 160.0);
    let mut samples: Vec<[f64; 3]> = Vec::new();
    for (pts, z) in &local_lines {
        if pts.len() == 1 {
            samples.push([pts[0][0], pts[0][1], *z]);
            continue;
        }
        for w in pts.windows(2) {
            let dx = w[1][0] - w[0][0];
            let dy = w[1][1] - w[0][1];
            let len = dx.hypot(dy);
            let segs = ((len / step).ceil() as usize).clamp(1, 64);
            for s in 0..=segs {
                let t = s as f64 / segs as f64;
                samples.push([w[0][0] + dx * t, w[0][1] + dy * t, *z]);
            }
        }
    }
    // Downsample evenly if extremely dense DXF contours exceed 8,000 samples.
    if samples.len() > 8000 {
        let stride = samples.len().div_ceil(8000).max(2);
        samples = samples.into_iter().step_by(stride).collect();
    }

    // 3. Initial grid via nearest-k IDW (power 2) + track pinned vertices near contour lines.
    let vx = target_cols + 1;
    let vy = target_rows + 1;
    let mut grid = vec![0.0; vx * vy];
    let mut pinned = vec![false; vx * vy];
    let pin_radius_sq = (0.35 * target_width_m).powi(2);

    for r in 0..vy {
        let py = r as f64 * target_width_m;
        for c in 0..vx {
            let px = c as f64 * target_width_m;
            let mut w_sum = 0.0;
            let mut z_sum = 0.0;
            let mut best_d2 = f64::INFINITY;
            let mut best_z = samples[0][2];
            for s in &samples {
                let d2 = (px - s[0]).powi(2) + (py - s[1]).powi(2);
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_z = s[2];
                }
                if d2 < 1e-12 {
                    w_sum = 1.0;
                    z_sum = s[2];
                    break;
                }
                let w = 1.0 / d2;
                w_sum += w;
                z_sum += w * s[2];
            }
            let idx = r * vx + c;
            if best_d2 <= pin_radius_sq {
                grid[idx] = best_z;
                pinned[idx] = true;
            } else {
                grid[idx] = if w_sum > 0.0 { z_sum / w_sum } else { best_z };
            }
        }
    }

    // 4. Constrained Laplacian smoothing (12 passes) to remove IDW bullseyes while holding contours fixed.
    let mut next = grid.clone();
    for _ in 0..12 {
        for r in 0..vy {
            for c in 0..vx {
                let idx = r * vx + c;
                if pinned[idx] {
                    next[idx] = grid[idx];
                    continue;
                }
                let mut sum: f64 = 0.0;
                let mut cnt: f64 = 0.0;
                if c > 0 {
                    sum += grid[idx - 1];
                    cnt += 1.0;
                }
                if c + 1 < vx {
                    sum += grid[idx + 1];
                    cnt += 1.0;
                }
                if r > 0 {
                    sum += grid[idx - vx];
                    cnt += 1.0;
                }
                if r + 1 < vy {
                    sum += grid[idx + vx];
                    cnt += 1.0;
                }
                next[idx] = 0.5 * grid[idx] + 0.5 * (sum / cnt.max(1.0));
            }
        }
        std::mem::swap(&mut grid, &mut next);
    }

    for v in &mut grid {
        *v = (*v * 100.0).round() / 100.0;
    }
    let min_e = grid.iter().copied().fold(f64::INFINITY, f64::min);
    let max_e = grid.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mode = if geo_overlaps {
        "georeferenced"
    } else {
        "fit to site extent"
    };

    Ok(ImportedElevationGrid {
        format: format.to_string(),
        crs,
        cols: target_cols,
        rows: target_rows,
        vertex_up_m: grid,
        min_elevation_m: min_e,
        max_elevation_m: max_e,
        source_width: contours.len(),
        source_height: samples.len(),
        summary: format!(
            "Interpolated {} contour features ({mode}, {:.1}–{:.1} m) from {label}",
            contours.len(),
            min_e,
            max_e
        ),
        source_sha256,
    })
}

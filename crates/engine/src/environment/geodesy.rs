//! Horizontal WGS 84, SIRGAS 2000, and UTM coordinates on a plot's local tangent plane
//! (heights fixed at zero on the WGS 84 / GRS 80 ellipsoid).
use crate::{Error, Metres, Result};
use serde::{Deserialize, Serialize};

const WGS84_A: f64 = 6_378_137.0;
const WGS84_F: f64 = 1.0 / 298.257_223_563;
const WGS84_E2: f64 = WGS84_F * (2.0 - WGS84_F);
const UTM_K0: f64 = 0.9996;
const UTM_FALSE_EASTING: f64 = 500_000.0;
const UTM_FALSE_NORTHING_SOUTH: f64 = 10_000_000.0;

/// Supported coordinate reference systems for GIS/CAD spatial imports.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CrsSpec {
    /// Geographic degrees (WGS 84 EPSG:4326 or SIRGAS 2000 EPSG:4674).
    Wgs84,
    /// Universal Transverse Mercator projected metres (WGS 84 or SIRGAS 2000 ellipsoid).
    Utm { zone: u8, south_hemisphere: bool },
    /// Plot-local East-North metres (unprojected CAD / survey grid).
    LocalEnu,
}

impl CrsSpec {
    /// Resolve common EPSG codes used by global GIS, SRTM/Copernicus, Embrapa, IBGE, and SICAR/CAR.
    pub fn from_epsg(code: u32) -> Option<Self> {
        match code {
            // Geographic: WGS 84, SIRGAS 2000, NAD83, ETRS89
            4326 | 4674 | 4269 | 4258 => Some(Self::Wgs84),
            // WGS 84 / UTM North (zones 1..=60)
            32601..=32660 => Some(Self::Utm {
                zone: (code - 32600) as u8,
                south_hemisphere: false,
            }),
            // WGS 84 / UTM South (zones 1..=60)
            32701..=32760 => Some(Self::Utm {
                zone: (code - 32700) as u8,
                south_hemisphere: true,
            }),
            // SIRGAS 2000 / UTM North (zones 11N..=22N)
            31965..=31976 => Some(Self::Utm {
                zone: (code - 31954) as u8,
                south_hemisphere: false,
            }),
            // SIRGAS 2000 / UTM South (zones 17S..=25S — covers all of Brazil)
            31977..=31985 => Some(Self::Utm {
                zone: (code - 31960) as u8,
                south_hemisphere: true,
            }),
            // SAD69 / UTM South (legacy Brazilian maps, zones 18S..=25S)
            29188..=29195 => Some(Self::Utm {
                zone: (code - 29170) as u8,
                south_hemisphere: true,
            }),
            // SIRGAS 2000 / UTM zones in newer EPSG range (26S..27S rarely used)
            _ => None,
        }
    }

    /// Parse an Esri WKT `.prj` string into a supported CRS specification.
    pub fn from_prj_wkt(wkt: &str) -> Option<Self> {
        let trimmed = wkt.trim();
        if trimmed.is_empty() {
            return None;
        }
        let upper = trimmed.to_ascii_uppercase();
        if upper.starts_with("GEOGCS[") || upper.starts_with("GEOGCRS[") {
            return Some(Self::Wgs84);
        }
        if upper.starts_with("PROJCS[") || upper.starts_with("PROJCRS[") {
            // 1. Check explicit projected EPSG code (WKT1 AUTHORITY["EPSG","..."] or WKT2 ID["EPSG",...]).
            // Never fall back to an inner geographic GEOGCS code (< 10_000) for a projected CRS.
            if let Some(code) = extract_wkt_projected_epsg(&upper)
                && let Some(spec) = Self::from_epsg(code)
            {
                return Some(spec);
            }
            // 2. Parse "UTM_Zone_23S" / "UTM zone 23S" / "UTM_ZONE_23N" patterns in the PROJCS/PROJCRS name.
            if let Some(spec) = parse_utm_from_name(&upper) {
                return Some(spec);
            }
            // 3. Infer UTM zone from Transverse_Mercator parameters (WKT1 and WKT2).
            if upper.contains("TRANSVERSE_MERCATOR") || upper.contains("TRANSVERSE MERCATOR") {
                let cm = extract_wkt_parameter(&upper, "CENTRAL_MERIDIAN")
                    .or_else(|| extract_wkt_parameter(&upper, "LONGITUDE OF NATURAL ORIGIN"))?;
                let fnorth = extract_wkt_parameter(&upper, "FALSE_NORTHING")
                    .or_else(|| extract_wkt_parameter(&upper, "FALSE NORTHING"))
                    .unwrap_or(0.0);
                let scale = extract_wkt_parameter(&upper, "SCALE_FACTOR")
                    .or_else(|| extract_wkt_parameter(&upper, "SCALE FACTOR AT NATURAL ORIGIN"))
                    .unwrap_or(0.9996);
                let zone_f = ((cm + 183.0) / 6.0).round();
                if (scale - 0.9996).abs() < 1e-3 && (1.0..=60.0).contains(&zone_f) {
                    return Some(Self::Utm {
                        zone: zone_f as u8,
                        south_hemisphere: fnorth > 1_000_000.0,
                    });
                }
            }
        }
        None
    }

    /// Convert a `(x, y)` coordinate in this CRS to WGS 84 `(lat, lon)`.
    /// Returns `None` for `LocalEnu` because it is unprojected.
    pub fn to_wgs84(self, x: f64, y: f64) -> Result<Option<Wgs84Point>> {
        match self {
            Self::Wgs84 => {
                let pt = Wgs84Point {
                    latitude_deg: y,
                    longitude_deg: x,
                };
                pt.validate()?;
                Ok(Some(pt))
            }
            Self::Utm {
                zone,
                south_hemisphere,
            } => Ok(Some(utm_to_wgs84(x, y, zone, south_hemisphere)?)),
            Self::LocalEnu => Ok(None),
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Wgs84 => "WGS 84 / SIRGAS 2000 (geographic)".to_string(),
            Self::Utm {
                zone,
                south_hemisphere,
            } => format!(
                "UTM Zone {}{}",
                zone,
                if south_hemisphere { 'S' } else { 'N' }
            ),
            Self::LocalEnu => "Local ENU (metres)".to_string(),
        }
    }
}

fn extract_wkt_projected_epsg(upper: &str) -> Option<u32> {
    // Only extract projected EPSG codes (>= 10_000) so an unsupported PROJCS (e.g. Web Mercator 3857)
    // never silently falls back to an inner GEOGCS["WGS 84", AUTHORITY["EPSG","4326"]].
    let mut best: Option<u32> = None;
    for needle in ["AUTHORITY[\"EPSG\",\"", "ID[\"EPSG\","] {
        let mut start = 0;
        while let Some(pos) = upper[start..].find(needle) {
            let rest = &upper[start + pos + needle.len()..];
            let digits: String = rest
                .trim_start_matches(['"', ' '])
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(code) = digits.parse::<u32>()
                && code >= 10_000
                && CrsSpec::from_epsg(code).is_some()
            {
                best = Some(code);
            }
            start += pos + needle.len();
        }
    }
    best
}

fn parse_utm_from_name(upper: &str) -> Option<CrsSpec> {
    let header_end = upper.find(',').unwrap_or(upper.len().min(120));
    let name = &upper[..header_end];
    let idx = name.find("ZONE")?;
    let after = &name[idx + 4..];
    let digits_start = after.find(|c: char| c.is_ascii_digit())?;
    let after_digits = &after[digits_start..];
    let digits_len = after_digits
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if digits_len == 0 || digits_len > 2 {
        return None;
    }
    let zone: u8 = after_digits[..digits_len].parse().ok()?;
    if !(1..=60).contains(&zone) {
        return None;
    }
    let hemi_tail = after_digits[digits_len..].trim_start_matches(['_', ' ', '-']);
    let south = if hemi_tail.starts_with('S') {
        true
    } else if hemi_tail.starts_with('N') {
        false
    } else {
        extract_wkt_parameter(upper, "FALSE_NORTHING").unwrap_or(0.0) > 1_000_000.0
    };
    Some(CrsSpec::Utm {
        zone,
        south_hemisphere: south,
    })
}

fn extract_wkt_parameter(upper: &str, key: &str) -> Option<f64> {
    let pat = format!("PARAMETER[\"{key}\",");
    let pos = upper.find(&pat)?;
    let rest = &upper[pos + pat.len()..];
    let end = rest.find([',', ']'])?;
    rest[..end].trim().parse::<f64>().ok()
}

/// Convert UTM projected coordinates `(easting_m, northing_m)` on WGS 84 / GRS 80 to WGS 84 degrees.
pub fn utm_to_wgs84(
    easting_m: f64,
    northing_m: f64,
    zone: u8,
    south_hemisphere: bool,
) -> Result<Wgs84Point> {
    if !(1..=60).contains(&zone) || !easting_m.is_finite() || !northing_m.is_finite() {
        return Err(Error::Invalid("UTM zone or coordinates out of domain"));
    }
    let x = easting_m - UTM_FALSE_EASTING;
    let y = if south_hemisphere {
        northing_m - UTM_FALSE_NORTHING_SOUTH
    } else {
        northing_m
    };
    let e2 = WGS84_E2;
    let e4 = e2 * e2;
    let e6 = e4 * e2;
    let ep2 = e2 / (1.0 - e2);

    let m = y / UTM_K0;
    let mu = m / (WGS84_A * (1.0 - e2 / 4.0 - 3.0 * e4 / 64.0 - 5.0 * e6 / 256.0));
    let e1 = (1.0 - (1.0 - e2).sqrt()) / (1.0 + (1.0 - e2).sqrt());
    let e1_2 = e1 * e1;
    let e1_3 = e1_2 * e1;
    let e1_4 = e1_2 * e1_2;

    let phi1 = mu
        + (3.0 * e1 / 2.0 - 27.0 * e1_3 / 32.0) * (2.0 * mu).sin()
        + (21.0 * e1_2 / 16.0 - 55.0 * e1_4 / 32.0) * (4.0 * mu).sin()
        + (151.0 * e1_3 / 96.0) * (6.0 * mu).sin()
        + (1097.0 * e1_4 / 512.0) * (8.0 * mu).sin();

    let (sin_p, cos_p) = phi1.sin_cos();
    let tan_p = sin_p / cos_p;
    let c1 = ep2 * cos_p * cos_p;
    let t1 = tan_p * tan_p;
    let sin2 = sin_p * sin_p;
    let n1 = WGS84_A / (1.0 - e2 * sin2).sqrt();
    let r1 = WGS84_A * (1.0 - e2) / (1.0 - e2 * sin2).powf(1.5);
    let d = x / (n1 * UTM_K0);
    let d2 = d * d;
    let d3 = d2 * d;
    let d4 = d2 * d2;
    let d5 = d4 * d;
    let d6 = d4 * d2;

    let lat_rad = phi1
        - (n1 * tan_p / r1)
            * (d2 / 2.0 - (5.0 + 3.0 * t1 + 10.0 * c1 - 4.0 * c1 * c1 - 9.0 * ep2) * d4 / 24.0
                + (61.0 + 90.0 * t1 + 298.0 * c1 + 45.0 * t1 * t1 - 252.0 * ep2 - 3.0 * c1 * c1)
                    * d6
                    / 720.0);

    let lon0_rad = ((f64::from(zone) - 1.0) * 6.0 - 180.0 + 3.0).to_radians();
    let lon_rad = lon0_rad
        + (d - (1.0 + 2.0 * t1 + c1) * d3 / 6.0
            + (5.0 - 2.0 * c1 + 28.0 * t1 - 3.0 * c1 * c1 + 8.0 * ep2 + 24.0 * t1 * t1) * d5
                / 120.0)
            / cos_p;

    let lon_deg = ((lon_rad.to_degrees() + 180.0).rem_euclid(360.0)) - 180.0;
    let pt = Wgs84Point {
        latitude_deg: lat_rad.to_degrees(),
        longitude_deg: lon_deg,
    };
    pt.validate()?;
    Ok(pt)
}

/// Convert a WGS 84 geographic point to UTM projected metres `(easting_m, northing_m)` in a given zone.
pub fn wgs84_to_utm(point: Wgs84Point, zone: u8, south_hemisphere: bool) -> Result<[f64; 2]> {
    point.validate()?;
    if !(1..=60).contains(&zone) {
        return Err(Error::Invalid("UTM zone out of range 1..=60"));
    }
    let lat = point.latitude_deg.to_radians();
    let lon0_deg = (f64::from(zone) - 1.0) * 6.0 - 180.0 + 3.0;
    let mut dlon_deg = point.longitude_deg - lon0_deg;
    if dlon_deg > 180.0 {
        dlon_deg -= 360.0;
    } else if dlon_deg < -180.0 {
        dlon_deg += 360.0;
    }
    let dlon = dlon_deg.to_radians();
    let e2 = WGS84_E2;
    let e4 = e2 * e2;
    let e6 = e4 * e2;
    let ep2 = e2 / (1.0 - e2);

    let (sin_lat, cos_lat) = lat.sin_cos();
    let tan_lat = sin_lat / cos_lat;
    let n = WGS84_A / (1.0 - e2 * sin_lat * sin_lat).sqrt();
    let t = tan_lat * tan_lat;
    let c = ep2 * cos_lat * cos_lat;
    let a = cos_lat * dlon;
    let a2 = a * a;
    let a3 = a2 * a;
    let a4 = a2 * a2;
    let a5 = a4 * a;
    let a6 = a4 * a2;

    let m = WGS84_A
        * ((1.0 - e2 / 4.0 - 3.0 * e4 / 64.0 - 5.0 * e6 / 256.0) * lat
            - (3.0 * e2 / 8.0 + 3.0 * e4 / 32.0 + 45.0 * e6 / 1024.0) * (2.0 * lat).sin()
            + (15.0 * e4 / 256.0 + 45.0 * e6 / 1024.0) * (4.0 * lat).sin()
            - (35.0 * e6 / 3072.0) * (6.0 * lat).sin());

    let easting = UTM_FALSE_EASTING
        + UTM_K0
            * n
            * (a + (1.0 - t + c) * a3 / 6.0
                + (5.0 - 18.0 * t + t * t + 72.0 * c - 58.0 * ep2) * a5 / 120.0);
    let mut northing = UTM_K0
        * (m + n
            * tan_lat
            * (a2 / 2.0
                + (5.0 - t + 9.0 * c + 4.0 * c * c) * a4 / 24.0
                + (61.0 - 58.0 * t + t * t + 600.0 * c - 330.0 * ep2) * a6 / 720.0));
    if south_hemisphere {
        northing += UTM_FALSE_NORTHING_SOUTH;
    }
    Ok([easting, northing])
}

#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wgs84Point {
    pub latitude_deg: f64,
    pub longitude_deg: f64,
}

impl Wgs84Point {
    pub fn validate(self) -> Result<()> {
        if !(-90.0..=90.0).contains(&self.latitude_deg)
            || !(-180.0..=180.0).contains(&self.longitude_deg)
        {
            return Err(Error::Invalid("WGS 84 latitude or longitude outside range"));
        }
        Ok(())
    }

    pub fn east_north_from(self, origin: Self) -> Result<[Metres; 2]> {
        self.validate()?;
        origin.validate()?;
        // Rotate longitude so the origin lies on the XZ meridian before projecting.
        let delta = self.longitude_deg - origin.longitude_deg;
        let delta = if delta.abs() > 180. {
            delta - delta.signum() * 360.
        } else {
            delta
        };
        let (sin_delta, cos_delta) = delta.to_radians().sin_cos();
        let (sin_lat, cos_lat) = self.latitude_deg.to_radians().sin_cos();
        let (sin_origin, cos_origin) = origin.latitude_deg.to_radians().sin_cos();
        if sin_origin * sin_lat + cos_origin * cos_lat * cos_delta <= 0. {
            return Err(Error::Invalid(
                "point outside local tangent plane hemisphere",
            ));
        }
        let (radius, z) = meridian(sin_lat, cos_lat);
        let (radius_origin, z_origin) = meridian(sin_origin, cos_origin);
        Ok([
            Metres(radius * sin_delta),
            Metres(
                -sin_origin * (radius * cos_delta - radius_origin) + cos_origin * (z - z_origin),
            ),
        ])
    }

    /// Approximate inverse of [`Self::east_north_from`] for small/regional offsets (accurate to < 1 mm over 100 km).
    pub fn offset_east_north(self, east_m: f64, north_m: f64) -> Result<Self> {
        self.validate()?;
        if !east_m.is_finite() || !north_m.is_finite() {
            return Err(Error::Invalid("non-finite ENU offset"));
        }
        let (sin_lat, cos_lat) = self.latitude_deg.to_radians().sin_cos();
        let denom = (1.0 - WGS84_E2 * sin_lat * sin_lat).sqrt();
        let n = WGS84_A / denom;
        let r_m = WGS84_A * (1.0 - WGS84_E2) / (denom * denom * denom);
        // Refine via 2 Newton steps using the exact forward projection.
        let mut lat = self.latitude_deg + (north_m / r_m).to_degrees();
        let mut lon = self.longitude_deg + (east_m / (n * cos_lat.max(1e-6))).to_degrees();
        for _ in 0..3 {
            let candidate = Self {
                latitude_deg: lat.clamp(-89.9999, 89.9999),
                longitude_deg: ((lon + 180.0).rem_euclid(360.0)) - 180.0,
            };
            let [e, n_val] = candidate.east_north_from(self)?;
            let de = east_m - e.0;
            let dn = north_m - n_val.0;
            if de.abs() < 1e-6 && dn.abs() < 1e-6 {
                return Ok(candidate);
            }
            lat += (dn / r_m).to_degrees();
            lon += (de / (n * cos_lat.max(1e-6))).to_degrees();
        }
        let out = Self {
            latitude_deg: lat.clamp(-89.9999, 89.9999),
            longitude_deg: ((lon + 180.0).rem_euclid(360.0)) - 180.0,
        };
        out.validate()?;
        Ok(out)
    }
}

// Distance to the polar axis and equatorial plane on the reference ellipsoid.
fn meridian(sin_lat: f64, cos_lat: f64) -> (f64, f64) {
    let n = WGS84_A / (1. - WGS84_E2 * sin_lat * sin_lat).sqrt();
    (n * cos_lat, n * (1. - WGS84_E2) * sin_lat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reproduces_the_published_proj_topocentric_example() -> Result<()> {
        // PROJ's EPSG:9837 worked example uses a 73 m ellipsoid height at the
        // receiver. Restore its horizontal displacement along that point's local up.
        // The origin's 200 m height contributes only to up in the origin frame.
        let origin = Wgs84Point {
            latitude_deg: 55.,
            longitude_deg: 5.,
        };
        let point = Wgs84Point {
            latitude_deg: 53.80939444,
            longitude_deg: 2.12955,
        };
        let [east, north] = point.east_north_from(origin)?;
        let (sl, cl) = point.latitude_deg.to_radians().sin_cos();
        let (so, co) = origin.latitude_deg.to_radians().sin_cos();
        let (sd, cd) = (point.longitude_deg - origin.longitude_deg)
            .to_radians()
            .sin_cos();
        // PROJ publishes millimetres and defaults to GRS80, effectively identical here.
        assert!((east.0 + 73. * cl * sd - (-189_013.869)).abs() < 0.002);
        assert!((north.0 + 73. * (sl * co - cl * so * cd) - (-128_642.040)).abs() < 0.002);
        Ok(())
    }

    #[test]
    fn crosses_date_line_locally_and_rejects_the_far_side() -> Result<()> {
        let origin = Wgs84Point {
            latitude_deg: 12.,
            longitude_deg: 180.,
        };
        let same = Wgs84Point {
            longitude_deg: -180.,
            ..origin
        };
        assert_eq!(same.east_north_from(origin)?, [Metres(0.); 2]);
        let across = Wgs84Point {
            longitude_deg: -179.999,
            ..origin
        };
        let [east, north] = across.east_north_from(origin)?;
        assert!((100.0..112.).contains(&east.0) && north.0.abs() < 0.01);
        let distant = Wgs84Point {
            longitude_deg: 0.,
            ..origin
        };
        assert!(distant.east_north_from(origin).is_err());
        Ok(())
    }

    #[test]
    fn utm_roundtrip_and_epsg_sirgas2000() -> Result<()> {
        // São Paulo (SIRGAS 2000 / UTM Zone 23S, EPSG:31983)
        let sp = Wgs84Point {
            latitude_deg: -23.55052,
            longitude_deg: -46.63331,
        };
        let [e, n] = wgs84_to_utm(sp, 23, true)?;
        assert!((e - 333_287.0).abs() < 2.0, "e={e}");
        assert!((n - 7_394_586.0).abs() < 2.0, "n={n}");
        let back = utm_to_wgs84(e, n, 23, true)?;
        assert!((back.latitude_deg - sp.latitude_deg).abs() < 1e-7);
        assert!((back.longitude_deg - sp.longitude_deg).abs() < 1e-7);

        // Manaus (UTM Zone 20S, EPSG:31980)
        let manaus = Wgs84Point {
            latitude_deg: -3.11903,
            longitude_deg: -60.02173,
        };
        let [me, mn] = wgs84_to_utm(manaus, 20, true)?;
        let mback = utm_to_wgs84(me, mn, 20, true)?;
        assert!((mback.latitude_deg - manaus.latitude_deg).abs() < 1e-7);
        assert!((mback.longitude_deg - manaus.longitude_deg).abs() < 1e-7);

        // EPSG & PRJ WKT recognition
        assert_eq!(
            CrsSpec::from_epsg(31983),
            Some(CrsSpec::Utm {
                zone: 23,
                south_hemisphere: true
            })
        );
        assert_eq!(
            CrsSpec::from_epsg(32618),
            Some(CrsSpec::Utm {
                zone: 18,
                south_hemisphere: false
            })
        );
        assert_eq!(CrsSpec::from_epsg(4674), Some(CrsSpec::Wgs84));
        let wkt = r#"PROJCS["SIRGAS_2000_UTM_Zone_23S",GEOGCS["GCS_SIRGAS_2000",DATUM["D_SIRGAS_2000",SPHEROID["GRS_1980",6378137.0,298.257222101]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",500000.0],PARAMETER["False_Northing",10000000.0],PARAMETER["Central_Meridian",-45.0],PARAMETER["Scale_Factor",0.9996],PARAMETER["Latitude_Of_Origin",0.0],UNIT["Meter",1.0]]"#;
        assert_eq!(
            CrsSpec::from_prj_wkt(wkt),
            Some(CrsSpec::Utm {
                zone: 23,
                south_hemisphere: true
            })
        );

        // Unsupported PROJCS (Web Mercator EPSG:3857) must NEVER fall back to nested GEOGCS 4326.
        let web_mercator = r#"PROJCS["WGS 84 / Pseudo-Mercator",GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563]],PRIMEM["Greenwich",0],UNIT["degree",0.0174532925199433],AUTHORITY["EPSG","4326"]],PROJECTION["Mercator_1SP"],PARAMETER["central_meridian",0],PARAMETER["scale_factor",1],PARAMETER["false_easting",0],PARAMETER["false_northing",0],UNIT["metre",1],AUTHORITY["EPSG","3857"]]"#;
        assert_eq!(CrsSpec::from_prj_wkt(web_mercator), None);

        // WKT2 PROJCRS with ID["EPSG",31983] and LONGITUDE OF NATURAL ORIGIN
        let wkt2 = r#"PROJCRS["SIRGAS 2000 / UTM zone 23S",BASEGEOGCRS["SIRGAS 2000",DATUM["Sistema de Referencia Geocentrico para las AmericaS 2000",ELLIPSOID["GRS 1980",6378137,298.257222101]]],CONVERSION["UTM zone 23S",METHOD["Transverse Mercator"],PARAMETER["Latitude of natural origin",0],PARAMETER["Longitude of natural origin",-45],PARAMETER["Scale factor at natural origin",0.9996],PARAMETER["False easting",500000],PARAMETER["False northing",10000000]],ID["EPSG",31983]]"#;
        assert_eq!(
            CrsSpec::from_prj_wkt(wkt2),
            Some(CrsSpec::Utm {
                zone: 23,
                south_hemisphere: true
            })
        );

        // Antimeridian wrapping in UTM zone 60 / zone 1
        let fiji = Wgs84Point {
            latitude_deg: -17.7134,
            longitude_deg: 179.95,
        };
        let [fe, fn_] = wgs84_to_utm(fiji, 60, true)?;
        let fback = utm_to_wgs84(fe, fn_, 60, true)?;
        assert!((-180.0..=180.0).contains(&fback.longitude_deg));
        assert!((fback.latitude_deg - fiji.latitude_deg).abs() < 1e-6);

        // ENU inverse roundtrip
        let shifted = sp.offset_east_north(420.0, -310.0)?;
        let [re, rn] = shifted.east_north_from(sp)?;
        assert!((re.0 - 420.0).abs() < 1e-3);
        assert!((rn.0 - (-310.0)).abs() < 1e-3);
        Ok(())
    }
}

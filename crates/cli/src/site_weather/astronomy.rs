//! Independent diagnostic for the two published half-month windows. USNO
//! approximate solar coordinates (degrees, days since J2000.0) plus an
//! actual altitude crossing at rise and set. Used only by the field audit.
use super::*;
use ecosim::solar::DaylightConvention;

fn solar_altitude_sine(site: solar::Site, unix: i64) -> f64 {
    let days = (unix - 946728000) as f64 / 86400.;
    let anomaly = (357.529 + 0.98560028 * days).to_radians();
    let longitude = (280.459 + 0.98564736 * days).rem_euclid(360.);
    let apparent = (longitude + 1.915 * anomaly.sin() + 0.020 * (2. * anomaly).sin()).to_radians();
    let tilt = (23.439 - 0.00000036 * days).to_radians();
    let dec = (tilt.sin() * apparent.sin()).asin();
    let ra = (tilt.cos() * apparent.sin())
        .atan2(apparent.cos())
        .to_degrees();
    let utc_degrees = unix.rem_euclid(86400) as f64 / 240.;
    let angle = (utc_degrees - 180. + site.longitude_deg + longitude - ra).to_radians();
    let latitude = site.latitude_deg.to_radians();
    latitude.sin() * dec.sin() + latitude.cos() * dec.cos() * angle.cos()
}

// Audit site has both events on each local standard date. Reject a missing
// bracket rather than silently assigning a polar day or fabricating a time.
fn crossing(
    site: solar::Site,
    mut lo: i64,
    mut hi: i64,
    threshold: f64,
    rising: bool,
) -> Result<i64> {
    let above = |t| solar_altitude_sine(site, t) >= threshold;
    if above(lo) == rising || above(hi) != rising {
        return Err("solar event outside audit bracket".into());
    }
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if above(mid) == rising {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Ok(hi)
}

pub(super) fn compare_day(site: solar::Site, date: NaiveDate) -> Result<[f64; 3]> {
    let start = date.and_hms_opt(3, 0, 0).unwrap().and_utc().timestamp();
    let noon = start + 43200;
    let duration = |altitude: f64| -> Result<f64> {
        let threshold = altitude.to_radians().sin();
        let rise = crossing(site, start, noon, threshold, true)?;
        let set = crossing(site, noon, start + 86400, threshold, false)?;
        Ok((set - rise) as f64 / 3600.)
    };
    Ok([
        site.daylight_hours(Tick(noon), DaylightConvention::StandardSunriseSunset)?,
        duration(0.)?,
        duration(-50. / 60.)?,
    ])
}

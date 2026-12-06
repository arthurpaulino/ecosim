//! Development diagnostics on the already-scored June 2025 station records.
use super::*;

pub(super) const DATA: &[u8] =
    include_bytes!("../../../../../../../data/observations/uscrn-profile-june-2025.csv");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    wban: String,
    date_local: u32,
    solar_mj_m2: f64,
    vwc_10cm: f64,
    vwc_20cm: f64,
}

struct Profile {
    solar: Option<f64>,
    vwc_10: Option<f64>,
    vwc_20: Option<f64>,
}
pub(super) struct Profiles(BTreeMap<String, BTreeMap<u32, Profile>>);

impl Profiles {
    pub(super) fn read(bytes: &[u8], roster: &[(&str, &str)]) -> Result<Self> {
        let mut sites: BTreeMap<String, BTreeMap<u32, Profile>> = BTreeMap::new();
        let moisture = |v: f64| -> Result<Option<f64>> {
            if v == -99. {
                return Ok(None);
            }
            if !(0. ..=1.).contains(&v) {
                return Err("profile soil moisture outside range".into());
            }
            Ok(Some(v))
        };
        for record in csv::Reader::from_reader(bytes).deserialize::<RawProfile>() {
            let r = record?;
            if !roster.iter().any(|(id, _)| *id == r.wban)
                || !dates(2025).any(|d| d == r.date_local)
            {
                return Err("unexpected profile station or date".into());
            }
            let solar = (r.solar_mj_m2 != -9999.).then_some(r.solar_mj_m2);
            if solar.is_some_and(|v| !v.is_finite() || v < 0.) {
                return Err("invalid incident solar energy".into());
            }
            let p = Profile {
                solar,
                vwc_10: moisture(r.vwc_10cm)?,
                vwc_20: moisture(r.vwc_20cm)?,
            };
            if sites
                .entry(r.wban)
                .or_default()
                .insert(r.date_local, p)
                .is_some()
            {
                return Err("duplicate station profile date".into());
            }
        }
        Ok(Self(sites))
    }

    pub(super) fn diagnose(&self, wban: &str, days: &Station, fit: Calibration) -> Result<Value> {
        let Some(initial) = days.get(&20250531).and_then(|row| row.vwc_5cm) else {
            return Ok(Value::Null);
        };
        let floor = fit.lower.min(initial);
        let mut below = vec![];
        let mut dry_pairs = vec![];
        let mut model = Errors::default();
        let mut persistence = Errors::default();
        let sensor = |date: u32| self.0.get(wban)?.get(&date);
        let mut yesterday = 20250531;
        for today in dates(2025).skip(1) {
            let prior = yesterday;
            yesterday = today;
            let Some(b) = days.get(&today) else {
                continue;
            };
            let Some(end) = b.vwc_5cm else {
                continue;
            };
            if end < floor {
                below.push(today);
            }
            let Some(a) = days.get(&prior) else {
                continue;
            };
            let Some(start) = a.vwc_5cm else {
                continue;
            };
            if a.rain_mm != Some(0.) || b.rain_mm != Some(0.) {
                continue;
            }
            // Daily means on consecutive rain-free days obey the same one-day
            // recession when the exponential remains in its active regime.
            let (mut column, _) = fit.columns(start)?;
            let expected = column.advance(Metres(0.), 86400.)?.0 / THICKNESS_M;
            model.add(expected, end);
            persistence.add(start, end);
            let left = sensor(prior);
            let right = sensor(today);
            let delta = |a: Option<f64>, b: Option<f64>| Some(b? - a?);
            dry_pairs.push(json!({"from_date":prior,"date_local":today,"start_5cm":start,"observed_5cm":end,
                "predicted_5cm":expected,"observed_delta_5cm":end-start,"predicted_delta_5cm":expected-start,
                "observed_delta_10cm":delta(left.and_then(|p|p.vwc_10),right.and_then(|p|p.vwc_10)),
                "observed_delta_20cm":delta(left.and_then(|p|p.vwc_20),right.and_then(|p|p.vwc_20)),
                "solar_mj_m2":right.and_then(|p|p.solar)}));
        }
        Ok(
            json!({"minimum_reachable_vwc":floor,"dates_below_reachable_floor":below,
            "dry_pair_scores":if dry_pairs.is_empty() {Value::Null} else {json!({"spring_recession":model.metrics()?,"persistence":persistence.metrics()?})},
            "dry_pairs":dry_pairs}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_values_break_pairs_and_deeper_sensors_remain_optional() -> Result<()> {
        let roster = [("03758", "Durham")];
        let src = b"wban,date_local,solar_mj_m2,vwc_10cm,vwc_20cm\n03758,20250601,23.10,0.100,-99.000\n03758,20250602,21.00,0.090,0.110\n";
        let profiles = Profiles::read(src, &roster)?;
        let day = |rain_mm, vwc_5cm| Day { rain_mm, vwc_5cm };
        let site = Station::from([
            (20250531, day(Some(1.), Some(0.3))),
            (20250601, day(Some(0.), Some(0.25))),
            (20250602, day(Some(0.), Some(0.18))),
            (20250603, day(Some(0.), None)),
            (20250604, day(Some(0.), Some(0.1))),
        ]);
        let fit = Calibration {
            lower: 0.2,
            fraction: 0.5,
            ..calibration()?
        };
        let r = profiles.diagnose("03758", &site, fit)?;
        assert_eq!(
            r["dates_below_reachable_floor"],
            json!([20250602, 20250604])
        );
        assert_eq!(r["dry_pairs"].as_array().unwrap().len(), 1);
        let row = &r["dry_pairs"][0];
        assert!((row["predicted_5cm"].as_f64().unwrap() - 0.225).abs() < 1e-12);
        assert!((row["observed_delta_10cm"].as_f64().unwrap() + 0.01).abs() < 1e-12);
        assert!(row["observed_delta_20cm"].is_null());
        assert_eq!(row["solar_mj_m2"], 21.0);
        Ok(())
    }
}

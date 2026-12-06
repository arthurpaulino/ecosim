//! Daytime, horizontal open-field PPFD and subcanopy readings in a deciduous stand.
use super::{Errors, Result, Value, crown::optical_column, json};
use chrono::{FixedOffset, NaiveDateTime};
use ecosim::{Metres, checksum, living::Run};
use serde::Deserialize;
use std::io::Write;

const DATA: &[u8] = include_bytes!("../../../../data/observations/fair-hill-light.csv");
const SOURCE: &str = "https://doi.org/10.1371/journal.pone.0185894";
const FULL_LAI: f64 = 5.12;
const WOODY_AREA_INDEX: f64 = 1.21;
const SENSOR_HEIGHT_M: f64 = 1.75;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Visit {
    date: String,
    phase: String,
    sky: String,
    start_est: String,
    end_est: String,
    open_ppfd: f64,
    subcanopy_mean_ppfd: f64,
    subcanopy_sd_ppfd: f64,
}

impl Visit {
    fn leafless(&self) -> Result<bool> {
        match self.phase.as_str() {
            "winter leafless" | "spring leafless" => Ok(true),
            "summer fully-leafed" | "autumnal fully-leafed" => Ok(false),
            _ => Err("stand LAI unavailable for this phenoseason".into()),
        }
    }

    fn scenario(&self, with_wood: bool) -> Result<Vec<u8>> {
        let utc = |clock: &str| -> Result<i64> {
            let time =
                NaiveDateTime::parse_from_str(&format!("{} {clock}", self.date), "%Y-%m-%d %H:%M")?;
            Ok(time
                .and_local_timezone(FixedOffset::west_opt(5 * 3600).unwrap())
                .unwrap()
                .timestamp())
        };
        let (start, end) = (utc(&self.start_est)?, utc(&self.end_est)?);
        let mut scene = optical_column(
            FULL_LAI,
            1.,
            "Full-cover horizontal foliage in one square metre. Ideal horizontal-leaf extinction. Fair Hill site LAI and mean canopy height from Hudson et al. (2017).",
            23.,
        )?;
        if self.leafless()? {
            scene["organ_allocation"]["initial"]["leaf_fraction"] = json!(0.);
        }
        if with_wood {
            scene["plants"][0]["cohort"] = json!({
                "model":"stand-size-class","stock_basis":"class_total","stems":1,
                "taxon":"Fair Hill mixed deciduous overstory","established_at":start,
                "foliage_patch":{"west_m":0.,"east_m":1.,"south_m":0.,"north_m":1.},
                "woody_area_index":WOODY_AREA_INDEX,
                "provenance":"Hudson et al. (2017), https://doi.org/10.1371/journal.pone.0185894, report woody area index 1.21. One model record represents a normalized square metre of the stand. Stem count, establishment date, carbon and height plane are bookkeeping assumptions. Unit extinction for wood and foliage is an idealization."
            });
        }
        scene["step_seconds"] = json!(end - start);
        let env = &mut scene["environment"];
        env["site"] =
            json!({"latitude_deg":39.+42./60.+37./3600.,"longitude_deg":-(75.+50./60.+56./3600.)});
        env["forcing"] = json!([{"start":start,"end":end,"total_horizontal_ppfd":self.open_ppfd,"ppfd_timing":"held_horizontal",
            "wind_east_m_s":0.,"wind_north_m_s":0.,"rain_m":0.}]);
        env["forcing_source"] = json!({"provider":"Hudson et al. (2017), Table 2","station":"Fair Hill NRMA, Maryland, open field",
            "source_url":SOURCE,"projection_sha256":checksum(DATA),
            "interval_support":"Open reading held constant through the reported field visit. Table 2 clock interpreted as EST (UTC−05). Diffuse fraction unmeasured.",
            "measured_variables":["total_horizontal_ppfd"],"assumed_variables":["wind_east_m_s","wind_north_m_s","rain_m"]});
        let mut bytes = serde_json::to_vec(&scene)?;
        bytes.push(b'\n');
        Ok(bytes)
    }
}

fn visits() -> Result<Vec<Visit>> {
    Ok(csv::Reader::from_reader(DATA)
        .deserialize()
        .collect::<std::result::Result<_, _>>()?)
}

pub(crate) fn export(date: &str, with_wood: bool) -> Result<()> {
    let visit = visits()?
        .into_iter()
        .find(|v| v.date == date)
        .ok_or("date outside the Fair Hill leafless and fully-leafed visits")?;
    let bytes = visit.scenario(with_wood)?;
    Run::from_json(&bytes)?;
    Ok(std::io::stdout().lock().write_all(&bytes)?)
}

pub(crate) fn report() -> Result<Value> {
    let mut model = [Errors::default(), Errors::default()];
    let mut open = [Errors::default(), Errors::default()];
    let mut wood = [Errors::default(), Errors::default()];
    let mut rows = Vec::new();
    for visit in visits()? {
        let i = usize::from(!visit.leafless()?);
        let bytes = visit.scenario(false)?;
        let mut run = Run::from_json(&bytes)?;
        let profile = run.crown_profile(Metres(0.5), Metres(0.5), &[Metres(SENSOR_HEIGHT_M)])?;
        let reading = &profile.readings[0];
        model[i].add(reading.ppfd, visit.subcanopy_mean_ppfd);
        open[i].add(profile.open_ppfd, visit.subcanopy_mean_ppfd);
        let state = run.seek(profile.interval_end)?.hash()?;
        let wood_bytes = visit.scenario(true)?;
        let mut patch = Run::from_json(&wood_bytes)?;
        let wood_profile =
            patch.crown_profile(Metres(0.5), Metres(0.5), &[Metres(SENSOR_HEIGHT_M)])?;
        let received = wood_profile.readings[0].ppfd;
        wood[i].add(received, visit.subcanopy_mean_ppfd);
        let wood_state = patch.seek(wood_profile.interval_end)?;
        let wood_result = json!({"profile":wood_profile,"error_ppfd":received-visit.subcanopy_mean_ppfd,
            "scenario_sha256":checksum(&wood_bytes),"state_sha256":wood_state.hash()?,"photons":wood_state.photons,
            "manifest_sha256":patch.manifest_hash()?});
        rows.push(json!({"date":visit.date,"phenoseason":visit.phase,"sky":visit.sky,"profile":profile,
            "observed_mean_ppfd":visit.subcanopy_mean_ppfd,"observed_sd_ppfd":visit.subcanopy_sd_ppfd,
            "error_ppfd":reading.ppfd-visit.subcanopy_mean_ppfd,"scenario_sha256":checksum(&bytes),
            "manifest_sha256":run.manifest_hash()?,"state_sha256":state,"with_woody_area":wood_result}));
    }
    let mut comparisons = vec![];
    for (i, phase) in ["leafless", "fully leafed"].into_iter().enumerate() {
        comparisons.push(
            json!({"target":format!("Fair Hill subcanopy, {phase}"),"units":"µmol photons m⁻² s⁻¹",
            "support":"one Maryland stand, six author-selected site visits per foliage state",
            "model":model[i].metrics()?,"baselines":{"open_field":open[i].metrics()?}}),
        );
        comparisons.push(json!({"target":format!("Fair Hill subcanopy with woody area, {phase}"),
            "units":"µmol photons m⁻² s⁻¹","support":"same six previously examined visits and measured stand area indices",
            "model":wood[i].metrics()?,"baselines":{"foliage_only":model[i].metrics()?,"open_field":open[i].metrics()?}}));
    }
    Ok(
        json!({"protocol":"fair-hill-conditional-light","status":"retrospective structural diagnostic, one independent site, no fitted coefficients",
        "source":SOURCE,"projection_sha256":checksum(DATA),"scorer_sha256":checksum(include_bytes!("fair_hill.rs")),
        "reported_foliated_lai":FULL_LAI,"reported_woody_area_index":WOODY_AREA_INDEX,
        "assumptions":"One flat uniform column. Leafless LAI zero. Fully-leafed LAI uses the stand value. Woody area and leaves share the same height and unit extinction in the woody-area comparison. Open PPFD held through each visit. Branch geometry and terrain variation remain unresolved.",
        "coverage":"All twelve Table 2 visits classified as leafless or fully-leafed. Nine transitional visits have no visit-specific LAI.",
        "visits":rows,"comparisons":comparisons}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn field_column_keeps_outcomes_out_of_setup_and_preserves_visit_support() -> Result<()> {
        let mut rows = visits()?;
        assert_eq!(rows.len(), 12);
        let leafless = &rows[0];
        let winter = Run::from_json(&leafless.scenario(false)?)?;
        let p = winter.crown_profile(Metres(0.5), Metres(0.5), &[Metres(1.75)])?;
        assert_eq!(
            (p.interval_start.0, p.interval_end.0),
            (1391102460, 1391104260)
        );
        assert_eq!(p.readings[0].leaf_area_index_above, 0.);
        assert_eq!(p.readings[0].ppfd, 1017.9);
        let summer = rows.iter_mut().find(|v| v.date == "2014-07-05").unwrap();
        let bytes = summer.scenario(false)?;
        let wood_bytes = summer.scenario(true)?;
        summer.subcanopy_mean_ppfd = 0.;
        summer.subcanopy_sd_ppfd = 0.;
        assert_eq!(summer.scenario(false)?, bytes);
        assert_eq!(summer.scenario(true)?, wood_bytes);
        let r = Run::from_json(&bytes)?;
        let p = r.crown_profile(Metres(0.5), Metres(0.5), &[Metres(1.75), Metres(23.)])?;
        assert_eq!(p.readings[0].leaf_area_index_above, FULL_LAI);
        assert_eq!(p.readings[1].ppfd, 1694.9);
        assert!(p.readings[0].ppfd < p.readings[1].ppfd);
        Ok(())
    }
}

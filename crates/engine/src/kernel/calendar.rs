//! Documented species seasonal appearance calendars (`seasonal-calendar`).
//!
//! Separates observed regional phenology calendars (flowering, fruiting and optional
//! foliage density ranges) from artist-selected colours (`stated_illustrative`), and
//! never alters biological simulation state.
use super::*;

pub const SEASONAL_CALENDAR_MODEL: &str = "seasonal-calendar";
pub const SEASONAL_APPEARANCE_FORMAT: &str = "seasonal-appearance";

/// Exact civil `(year, month 1..=12, day_of_year 1..=366)` from Unix UTC seconds
/// using Howard Hinnant's civil-from-days algorithm.
pub fn utc_year_month_doy(unix_s: i64) -> (i32, u32, u32) {
    let days = unix_s.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy_mar = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365] from Mar 1
    let mp = (5 * doy_mar + 2) / 153; // [0, 11]
    let d = doy_mar - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = (y + i64::from(m <= 2)) as i32;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    const CUM: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let doy = CUM[(m - 1) as usize] + d as u32 + u32::from(leap && m > 2);
    (year, m as u32, doy)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IllustrativeAppearance {
    pub foliage_rgb: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flower_rgb: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fruit_rgb: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl IllustrativeAppearance {
    fn valid_rgb(rgb: [f64; 3]) -> bool {
        rgb.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v))
    }

    fn validate(&self) -> Result<()> {
        if !Self::valid_rgb(self.foliage_rgb)
            || self.flower_rgb.is_some_and(|c| !Self::valid_rgb(c))
            || self.fruit_rgb.is_some_and(|c| !Self::valid_rgb(c))
        {
            return Err(Error::Invalid(
                "illustrative appearance RGB channels must lie in [0, 1]",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeciesCalendar {
    pub taxon: String,
    #[serde(default)]
    pub plant_ids: Vec<PlantId>,
    pub source: String,
    pub region: String,
    pub observation_years: u32,
    pub monthly_flowering_pct: [f64; 12],
    pub monthly_fruiting_pct: [f64; 12],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_foliage_density: Option<[f64; 12]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncertainty_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub illustrative_appearance: Option<IllustrativeAppearance>,
}

fn plant_taxon(plant: &Plant) -> Option<&str> {
    plant
        .crown_survey
        .as_ref()
        .map(|s| s.taxon.as_str())
        .or_else(|| {
            plant
                .planting_record
                .as_ref()
                .and_then(|r| r.taxon.as_deref())
        })
        .or_else(|| plant.cohort.as_ref().map(|c| c.taxon.as_str()))
        .or(plant.seed_taxon.as_deref())
}

impl SpeciesCalendar {
    fn validate(&self) -> Result<()> {
        let pct_ok = |arr: &[f64; 12]| {
            arr.iter()
                .all(|v| v.is_finite() && (0.0..=100.0).contains(v))
        };
        if self.taxon.trim().is_empty()
            || self.source.trim().is_empty()
            || self.region.trim().is_empty()
            || self.observation_years == 0
            || !pct_ok(&self.monthly_flowering_pct)
            || !pct_ok(&self.monthly_fruiting_pct)
        {
            return Err(Error::Invalid("seasonal species calendar entry"));
        }
        if let Some(fol) = &self.monthly_foliage_density
            && !fol.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v))
        {
            return Err(Error::Invalid(
                "seasonal calendar foliage density must lie in [0, 1]",
            ));
        }
        if let Some(app) = &self.illustrative_appearance {
            app.validate()?;
        }
        Ok(())
    }

    fn matches(&self, plant: &Plant) -> bool {
        if !self.plant_ids.is_empty() && self.plant_ids.contains(&plant.id) {
            return true;
        }
        let target = self.taxon.trim();
        plant_taxon(plant).is_some_and(|t| t.trim().eq_ignore_ascii_case(target))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeasonalCalendars {
    pub model: String,
    pub entries: Vec<SpeciesCalendar>,
}

impl SeasonalCalendars {
    pub(super) fn validate(&self) -> Result<()> {
        if self.model != SEASONAL_CALENDAR_MODEL || self.entries.is_empty() {
            return Err(Error::Invalid("seasonal calendar configuration"));
        }
        for entry in &self.entries {
            entry.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PlantSeasonalAppearance {
    pub plant_id: PlantId,
    pub form: Form,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taxon: Option<String>,
    pub live_leaf_area_m2: f64,
    pub calendar_status: &'static str,
    pub calendar_claim_class: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observation_years: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flowering_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fruiting_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub documented_foliage_density: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uncertainty_note: Option<String>,
    pub appearance_claim_class: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub illustrative_appearance: Option<IllustrativeAppearance>,
    pub viewer_badge: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SeasonalAppearanceReport {
    pub format: &'static str,
    pub at_utc_s: Tick,
    pub utc_year: i32,
    pub utc_month: u32,
    pub utc_day_of_year: u32,
    pub scenario_sha256: String,
    pub manifest_sha256: String,
    pub state_sha256: String,
    pub plants: Vec<PlantSeasonalAppearance>,
    pub provenance_note: &'static str,
}

impl Run {
    /// Inspect documented seasonal calendars and labelled illustrative appearance for every
    /// living plant at the current committed UTC timestamp without altering simulation state.
    pub fn seasonal_appearance(&self) -> Result<SeasonalAppearanceReport> {
        let state = self.state();
        let (utc_year, utc_month, utc_day_of_year) = utc_year_month_doy(state.at.0);
        let month_idx = (utc_month - 1) as usize;
        let calendars = self.world.scenario.seasonal_calendars.as_ref();

        let plants = state
            .plants
            .iter()
            .map(|p| {
                let taxon = plant_taxon(p).map(str::to_owned);
                if let Some(cal) = calendars.and_then(|c| c.entries.iter().find(|e| e.matches(p))) {
                    let flw = cal.monthly_flowering_pct[month_idx];
                    let frt = cal.monthly_fruiting_pct[month_idx];
                    let fol = cal.monthly_foliage_density.map(|d| d[month_idx]);
                    let resolved_taxon = taxon.or_else(|| Some(cal.taxon.clone()));
                    let badge = format!(
                        "Calendar: {} ({} yr) · flw {:.0}% frt {:.0}% · Colour: illustrative",
                        cal.region, cal.observation_years, flw, frt
                    );
                    PlantSeasonalAppearance {
                        plant_id: p.id,
                        form: p.form,
                        taxon: resolved_taxon,
                        live_leaf_area_m2: p.leaf_area_m2,
                        calendar_status: "documented_calendar",
                        calendar_claim_class: "calibrated_calendar",
                        source: Some(cal.source.clone()),
                        region: Some(cal.region.clone()),
                        observation_years: Some(cal.observation_years),
                        flowering_pct: Some(flw),
                        fruiting_pct: Some(frt),
                        documented_foliage_density: fol,
                        uncertainty_note: cal.uncertainty_note.clone(),
                        appearance_claim_class: "stated_illustrative",
                        illustrative_appearance: cal.illustrative_appearance.clone(),
                        viewer_badge: badge,
                    }
                } else {
                    PlantSeasonalAppearance {
                        plant_id: p.id,
                        form: p.form,
                        taxon,
                        live_leaf_area_m2: p.leaf_area_m2,
                        calendar_status: "undocumented_species",
                        calendar_claim_class: "unknown",
                        source: None,
                        region: None,
                        observation_years: None,
                        flowering_pct: None,
                        fruiting_pct: None,
                        documented_foliage_density: None,
                        uncertainty_note: Some(
                            "No seasonal calendar supplied for this plant; timing unknown.".into(),
                        ),
                        appearance_claim_class: "stated_illustrative",
                        illustrative_appearance: None,
                        viewer_badge: "Seasonal timing: undocumented · Colour: illustrative".into(),
                    }
                }
            })
            .collect();

        Ok(SeasonalAppearanceReport {
            format: SEASONAL_APPEARANCE_FORMAT,
            at_utc_s: state.at,
            utc_year,
            utc_month,
            utc_day_of_year,
            scenario_sha256: self.input_hash().into(),
            manifest_sha256: self.manifest_hash()?,
            state_sha256: state.hash()?,
            plants,
            provenance_note: "Documented calendars report observed regional monthly phenophase frequencies; visual colours are artist-selected illustrations and never alter biological state.",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_date_matches_known_leap_and_non_leap_dates() {
        // 2015-09-01 00:00:00 UTC -> 2015, month 9, doy 244
        assert_eq!(utc_year_month_doy(1_441_065_600), (2015, 9, 244));
        // 2016-02-29 12:00:00 UTC -> 2016, month 2, doy 60
        assert_eq!(utc_year_month_doy(1_456_747_200), (2016, 2, 60));
        // 2016-03-01 00:00:00 UTC -> 2016, month 3, doy 61
        assert_eq!(utc_year_month_doy(1_456_790_400), (2016, 3, 61));
        // 2024-07-01 00:00:00 UTC -> 2024, month 7, doy 183
        assert_eq!(utc_year_month_doy(1_719_792_000), (2024, 7, 183));
    }
}

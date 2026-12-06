//! Command forms shown when the arguments match no command.
//! Each entry is one accepted form; the first word is the command name.

pub const FORMS: &[&str] = &[
    "burnley-irrigation [--scenario]",
    "landscape-clock [--scenario] [--columns N] [--rows N] [--years N] [--step-years N] [--seed S] [--fertility F] [--gap-fraction P] [--archive PATH]",
    "regional-landscape [--region VT|WV|SC] [--years N] [--seed S] [--with-disturbances]",
    "landscape-replicates SCENARIO --seeds N [--first-seed S] [--every YEARS] [--out DIR --epsg CODE --west M --south M [--prj WKT_FILE] [--all-years] [--species-rasters]]",
    "scoreboard [--json | --markdown]",
    "validate [--suite all|scoreboard|bio-accuracy] [--json | --markdown]",
    "tower-temperature",
    "wet-weather-check [--transfer]",
    "pue-water",
    "pue-drought",
    "pue-leaves",
    "pue-recovery",
    "pue-season",
    "pue-carbon [--daily-control]",
    "physiology-coupling",
    "bio-accuracy",
    "fia-trees [--held-out]",
    "fia-stands [--held-out]",
    "fia-ingrowth [--held-out]",
    "fia-disturbances [--held-out]",
    "fia-stand-disturbances [--held-out]",
    "fia-succession [--held-out]",
    "shorea-growth [--held-out]",
    "shorea-spatial [--held-out]",
    "seu-nico-light [--held-out]",
    "seu-nico-geometry",
    "planting-report PLAN [--markdown | --scenario]",
    "forecast-baseline (REQUEST_JSON | SCENARIO_WITH_BASELINE)",
    "bed-coupling (SCENARIO | --archive ARCHIVE UTC) BEDS_JSON [END_UTC_S [SAMPLE_SECONDS]]",
    "target-visibility (SCENARIO | --archive ARCHIVE UTC) TARGET_JSON",
    "seasonal-appearance SCENARIO [UTC]",
    "forest-opening-check SCENARIO --regions-only ECOREGION_LEGEND ECOREGION_GRID",
    "forest-opening-check SCENARIO TABLE COMMUNITY_GRID ECOREGION_LEGEND ECOREGION_GRID",
    "planning-areas ARCHIVE UTC RECTANGLES_JSON",
    "planning-water-use ARCHIVE START_UTC END_UTC RECTANGLES_JSON",
    "forest-map-window PROJECTED_ASCII SOURCE_PROJJSON WINDOW_JSON MAP_SOURCE",
    "forest-inventory TABLE TABLE_SOURCE",
    "forest-inventory TABLE FOREST_GRID TABLE_SOURCE MAP_SOURCE",
    "import-forest-stock BASE TABLE FOREST_GRID CROSSWALK",
    "import-ecoregions BASE LANDIS_LEGEND FOREST_GRID SOURCE",
    "import-community-grid BASE LEGEND_JSON FOREST_GRID",
    "forest-stem-map ARCHIVE UTC [TAXON] [--ascii]",
    "forest-presence-map ARCHIVE UTC TAXON [--ascii]",
    "forest-richness-map ARCHIVE UTC [--ascii]",
    "forest-oldest-map ARCHIVE UTC [TAXON] [--ascii]",
    "community-turnover ARCHIVE START END [MIN_HEIGHT_M]",
    "community-census ARCHIVE UTC",
    "crown-paths ARCHIVE START_UTC END_UTC EAST_M NORTH_M HEIGHT_M [SAMPLE_SECONDS]",
    "site-sky-view SCENARIO EAST_M NORTH_M HEIGHT_M AZIMUTH_SECTORS ELEVATION_BANDS",
    "site-light SCENARIO START_UTC END_UTC EAST_M NORTH_M HEIGHT_M [SAMPLE_SECONDS]",
    "plant-water-use ARCHIVE PLANT_ID START_UTC END_UTC",
    "topsoil-assay ARCHIVE OPENING_ASSAY_JSON END_UTC",
    "topsoil-assay ARCHIVE OPENING_ASSAY_JSON --compare CLOSING_ASSAY_JSON",
    "interval-balance ARCHIVE START_UTC END_UTC",
    "habitat-census ARCHIVE POPULATION START_UTC END_UTC",
    "compare-branches REFERENCE_ARCHIVE MANAGED_ARCHIVE UTC",
    "woody-structure ARCHIVE UTC PLANT_ID [--spread-above CROWN_BASE_M]",
    "root-zone-water ARCHIVE UTC PLANT_ID",
    "soil-sample ARCHIVE UTC EAST_M NORTH_M TOP_M BOTTOM_M",
    "import-soil-water SCENARIO CSV SOURCE PERIOD SUPPORT_NOTE",
    "light-exposure ARCHIVE START_UTC END_UTC EAST_M NORTH_M [--point] [--omit-plant ID] HEIGHT_M...",
    "light-profile ARCHIVE INTERVAL_END_UTC EAST_M NORTH_M [--point] [--omit-plant ID] HEIGHT_M...",
    "import-carbon SCENARIO CSV PROVENANCE_JSON",
    "forest-marking ARCHIVE CENSUS_UTC PLAN",
    "plan-events ARCHIVE FORK_UTC PLAN",
    "soil-window ARCHIVE UTC LAYER X Y WIDTH HEIGHT",
    "profile-run SCENARIO",
    "growth-summary SCENARIO [--days] [N...]",
    "import-inventory SCENARIO CSV SOURCE OBSERVATION_PERIOD [--wgs84-origin LAT_DEG LON_DEG]",
    "census-check ARCHIVE CSV SOURCE",
    "inventory SCENARIO [--growth-at TARGET_UTC_S]",
    "import-dbh-history SCENARIO CSV SOURCE",
    "apply-site-knowledge SCENARIO SITE_JSON",
    "fit-growth-pace SCENARIO [--out CALIBRATED_SCENARIO]",
    "import-uscrn-hourly SCENARIO WBAN STATION_FILE SOURCE_URL [--align-step]",
    "weather-timeline SCENARIO START_UTC END_UTC BINS",
    "wind-rose SCENARIO [START_UTC END_UTC]",
    "forcing SCENARIO UTC",
    "archive-info FILE",
    "archive-reassess FILE [--export-scenario NEW_FILE]",
    "archive-extract FILE state|scenario|events",
    "biomass-check",
    "stem-partition-check",
    "pearson-survival [--transfer | --scenario control|thin|full]",
    "roof-check",
    "models",
    "model ID",
    "ensemble EXPERIMENT",
    "ensemble-fields RAIN_EXPERIMENT",
    "stand-census ARCHIVE UTC [--bounds WEST_M SOUTH_M EAST_M NORTH_M] [HEIGHT_EDGE_M...]",
    "stand-resolution [--scenario pooled|stratified|individuals|patch-pooled|patch-stratified|patch-individuals]",
    "crown-position [--sensors]",
    "crown-check",
    "diffuse-sky [SCENARIO EAST_M NORTH_M HEIGHT_M]",
    "tree-shade",
    "orchard-cover",
    "orchard-light",
    "psii-check [--scenario sicot-moderate|sicot-bright|deltapine-transfer|patch-individuals|patch-stratified|patch-pooled]",
    "chamber-water [--scenario OBS_ID]",
    "fair-hill-light [--scenario YYYY-MM-DD [--with-wood]]",
    "bird-flight-check [--scenario]",
    "reproduce-soil-training",
    "water-season-check",
    "living-water-check [--scenario WBAN]",
    "import-terrain SCENE LOCAL_ENU.hdr SOURCE",
    "import-boundary FILE [--cell-m METRES] [--lat DEG --lon DEG]",
    "import-dem FILE COLS ROWS [--width-m METRES] [--lat DEG --lon DEG]",
    "import-weather FILE",
    "mcp [--studio [SESSION_FILE]] [--scenario FILE]",
    "growth-water",
    "juvenile-check",
    "trema-transfer",
    "survival-check [--recent]",
    "litter-check",
    "pollination-check [--scenario SITE-AFTERCARE]",
    "compare-leaf-trial PARENT_ARCHIVE ID TRIAL UTC",
    "derive-leaf (SCENARIO or --archive PARENT_ARCHIVE) ID TRIAL OUT",
    "surface-nitrogen SCENARIO UTC",
    "nutrient-resolution [SCENARIO]",
    "species [SCENARIO [--ppfd LEAF_PPFD]]",
    "species-library [--flagship courtyard|district|landscape] [--id SLUG] [--sample SEED] [--preset]",
    "reliability [--json]",
    "station-garden [--scenario]",
    "seasonal [SCENARIO]",
    "site-weather [A843_2013.csv A843_2014.csv]",
    "site-growth [--scenario]",
    "nitrogen",
    "garden [FILE UTC]",
    "living [FILE UTC]",
    "compare",
    "save-living FILE [SCENARIO.json]",
    "replay FILE",
    "export-history ARCHIVE",
    "convergence [FILE]",
    "resolution [--average-soil] [SCENARIO [CELL_WIDTH_M...]]",
    "demographic-resolution SCENARIO SEED[,SEED...] CELL_WIDTH_M...",
    "regrid SCENARIO CELL_WIDTH_M",
    "evaluate-leaf [PARAMETER_FILE]",
    "field-check",
    "field-check-hf224 FILE",
    "manage SCENARIO EVENTS ARCHIVE",
    "branch ARCHIVE UNIX_SECOND EVENTS OUT",
    "watering-regret DOSE_M3 REFERENCE_BEST_UPTAKE_M3 REFERENCE_CHOSEN_UPTAKE_M3",
];

fn name(form: &str) -> &str {
    form.split(' ').next().unwrap_or(form)
}

/// Edit distance between two short command names.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let substituted = diagonal + usize::from(ca != *cb);
            diagonal = row[j + 1];
            row[j + 1] = substituted.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// The forms worth showing for what was typed: every form of that command when the
/// name is known, the closest names when it looks like a typo, and otherwise the
/// list of command names.
pub fn message(typed: Option<&str>) -> String {
    let lines = |forms: Vec<&str>| {
        forms
            .iter()
            .map(|f| format!("  nature {f}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    if let Some(typed) = typed {
        let exact: Vec<&str> = FORMS.iter().copied().filter(|f| name(f) == typed).collect();
        if !exact.is_empty() {
            return format!("wrong arguments for `{typed}`. usage:\n{}", lines(exact));
        }
        let nearest = FORMS.iter().map(|f| distance(typed, name(f))).min();
        if let Some(best) = nearest.filter(|d| *d <= 3 && *d < typed.chars().count()) {
            let close: Vec<&str> = FORMS
                .iter()
                .copied()
                .filter(|f| distance(typed, name(f)) == best)
                .collect();
            return format!("unknown command `{typed}`. did you mean:\n{}", lines(close));
        }
    }
    let mut names: Vec<&str> = FORMS.iter().map(|f| name(f)).collect();
    names.sort_unstable();
    names.dedup();
    let head = match typed {
        Some(typed) => format!("unknown command `{typed}`. "),
        None => String::new(),
    };
    format!(
        "{head}usage: nature COMMAND [ARGUMENTS]\ncommands:\n  {}\nrun a command with no arguments to see its forms",
        names.join("\n  ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typo_names_the_intended_command_only() {
        let text = message(Some("light-profil"));
        assert!(text.starts_with("unknown command `light-profil`. did you mean:"));
        assert!(text.contains("nature light-profile "));
        assert_eq!(
            text.lines().count(),
            1 + FORMS.iter().filter(|f| name(f) == "light-profile").count()
        );
    }

    #[test]
    fn a_known_command_with_wrong_arguments_lists_all_of_its_forms() {
        let text = message(Some("forest-opening-check"));
        assert!(text.starts_with("wrong arguments for `forest-opening-check`"));
        assert_eq!(text.lines().count(), 3);
        assert!(
            text.lines()
                .skip(1)
                .all(|l| l.starts_with("  nature forest-opening-check "))
        );
    }

    #[test]
    fn nothing_close_lists_command_names_once_each() {
        for typed in [None, Some("zzzzzzzzzzzz")] {
            let text = message(typed);
            assert!(text.contains("usage: nature COMMAND"));
            assert_eq!(text.matches("\n  bed-coupling\n").count(), 1);
            assert!(!text.contains("BEDS_JSON"));
        }
    }

    #[test]
    fn every_form_starts_with_a_command_name() {
        let mut seen = std::collections::BTreeSet::new();
        for form in FORMS {
            assert!(seen.insert(*form), "duplicate usage form: {form}");
            let n = name(form);
            assert!(
                !n.is_empty()
                    && n.chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{form}"
            );
            let mut brackets = 0i32;
            let mut parens = 0i32;
            for c in form.chars() {
                match c {
                    '[' => brackets += 1,
                    ']' => brackets -= 1,
                    '(' => parens += 1,
                    ')' => parens -= 1,
                    _ => {}
                }
                assert!(
                    brackets >= 0 && parens >= 0,
                    "unbalanced delimiters: {form}"
                );
            }
            assert_eq!(brackets, 0, "unclosed brackets: {form}");
            assert_eq!(parens, 0, "unclosed parens: {form}");
        }
    }
}

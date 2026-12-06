#!/usr/bin/env bash
# Verify the desktop studio workflows against the release CLI on the same build.
set -euo pipefail
cd "$(dirname "$0")/.."
bash scripts/tests/viewer-reuse.sh
build_dir=$(mktemp -d)
trap 'rm -rf "$build_dir"' EXIT
export XDG_CONFIG_HOME="$build_dir/config" XDG_DATA_HOME="$build_dir/data" XDG_CACHE_HOME="$build_dir/cache"
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME"
godot_bin=$(./scripts/run.sh --print-godot)
./scripts/build-viewer.sh
cargo build --release --locked -p nature
nature="${CARGO_TARGET_DIR:-target}/release/nature"
check_viewer() {
    local log="$build_dir/godot-process.log"
    if ! "$godot_bin" --headless --path frontend/godot --script "$@" > "$log" 2>&1 ||
        grep -Eq '^(SCRIPT ERROR|ERROR):' "$log"; then
        cat "$log" >&2
        return 1
    fi
    cat "$log"
}
# End-to-end studio editor workflows and both seasonal siblings use the same CLI archives.
meadow="$build_dir/meadow"
mkdir "$meadow"
echo '[{"west_m":0,"east_m":48,"south_m":0,"north_m":40}]' > "$meadow/bounds.json"
echo '{"protocol":"area-sowing","at":1704114000,"template":1,"cells":[0,1,2,12,14],"seeds_per_m2":1,"mol_c_per_seed":0.001}' > "$meadow/area.json"
echo '{"protocol":"irrigation-schedule","first_at":1704114000,"applications":1,"target":{"kind":"point","east_m":10,"north_m":11},"volume_m3":0.02}' > "$meadow/water.json"
"$nature" save-living "$meadow/base.archive" data/flight-meadow.json > /dev/null
for alternative in area water; do
    "$nature" branch "$meadow/base.archive" 1704110400 "$meadow/$alternative.json" "$meadow/$alternative.archive" > /dev/null
    "$nature" planning-areas "$meadow/$alternative.archive" "$((1704110400+90*86400))" "$meadow/bounds.json" > "$meadow/$alternative.report"
done
ECOSIM_EDITOR_REF="$meadow" check_viewer res://tests/studio_workflow.gd
"$nature" save-living "$build_dir/poplar.archive" data/tilted-poplars.json > /dev/null
"$nature" woody-structure "$build_dir/poplar.archive" 1734480000 2 > "$build_dir/poplar.report"
ECOSIM_WOODY_REPORT="$build_dir/poplar.report" check_viewer res://tests/woody_posture.gd -- --scenario "$PWD/data/tilted-poplars.json"
check_viewer res://tests/surveyed_crown.gd -- --scenario "$PWD/data/croydon-planes.json"
echo 'plant_id,stock_id,tag,taxon,east_m,north_m,height_m,dbh_cm,dbh_height_m
1,1,A,Example,,,,12,1.3' > "$build_dir/dbh-opening.csv"
echo 'plant_id,tag,at_utc_s,opening_at_utc_s,dbh_cm,dbh_height_m
1,A,1655899200,1718971200,10,1.3' > "$build_dir/dbh-history.csv"
"$nature" import-inventory data/layered.json "$build_dir/dbh-opening.csv" 'Synthetic opening sheet' 'June 2024' > "$build_dir/dbh-opening.json"
"$nature" import-dbh-history "$build_dir/dbh-opening.json" "$build_dir/dbh-history.csv" 'Synthetic previous visit' > "$build_dir/dbh-project.json"
"$nature" save-living "$build_dir/dbh.archive" "$build_dir/dbh-project.json" > /dev/null
"$nature" inventory "$build_dir/dbh-project.json" --growth-at 1813579200 > "$build_dir/dbh-report.json"
ECOSIM_DBH_REPORT="$build_dir/dbh-report.json" check_viewer res://tests/diameter_history.gd -- --archive "$build_dir/dbh.archive"
cat > "$build_dir/site-knowledge.json" <<'JSON'
{
  "protocol": "site-knowledge",
  "soil": {
    "texture": "loam",
    "source": "Auger log 2026-06",
    "initial_wetness": 0.70,
    "layers": [
      { "thickness_m": 0.30, "texture": "sandy_loam" },
      { "thickness_m": 1.70, "texture": "loam" }
    ]
  },
  "rooting_depths": [{ "plant_id": 1, "depth_m": 2.0 }],
  "default_rooting_depths": true
}
JSON
"$nature" apply-site-knowledge "$build_dir/dbh-project.json" "$build_dir/site-knowledge.json" > "$build_dir/site-authored.json"
# One tagged tree and an hour of weather cannot calibrate growth: the fit is refused and
# the inspector says the project is uncalibrated.
if "$nature" fit-growth-pace "$build_dir/site-authored.json" --out "$build_dir/refused.json" > /dev/null 2>&1; then
    echo "fit-growth-pace accepted a single tree" >&2
    exit 1
fi
"$nature" save-living "$build_dir/site-authored.archive" "$build_dir/site-authored.json" > /dev/null
ECOSIM_EXPECT_SITE_SOIL=1 ECOSIM_EXPECT_GROWTH_PACE='Uncalibrated' \
    check_viewer res://tests/site_knowledge.gd -- --archive "$build_dir/site-authored.archive"
# Twelve tagged trees with a year between visits and a year of weather can be fitted.
node scripts/tests/tagged-stand.mjs > "$build_dir/tagged-stand.json"
"$nature" fit-growth-pace "$build_dir/tagged-stand.json" --out "$build_dir/site-calibrated.json" > "$build_dir/site-cal-report.json"
"$nature" save-living "$build_dir/site-calibrated.archive" "$build_dir/site-calibrated.json" > /dev/null
ECOSIM_EXPECT_GROWTH_PACE='Fitted (12 local trees)' \
    check_viewer res://tests/site_knowledge.gd -- --archive "$build_dir/site-calibrated.archive"
check_viewer res://tests/world_editor_review.gd
check_viewer res://tests/world_stock_picker.gd
check_viewer res://tests/place_building.gd -- --scenario "$PWD/data/oblique-roof.json"

# Check the world editor's count, residue destination and pruning input against independent plans.
plant_actions="$build_dir/plant-actions"
mkdir "$plant_actions"
echo '[{"west_m":0,"east_m":2,"south_m":0,"north_m":1}]' > "$plant_actions/bounds.json"
echo '[{"at":1718972100,"sequence":1,"action":{"kind":"prune","plant":1,"fraction":0.4}}]' > "$plant_actions/prune.json"
echo '[{"at":1718972100,"sequence":1,"action":{"kind":"thin_stems","plant":1,"stems":3,"fate":"leave_on_site"}}]' > "$plant_actions/thin.json"
for action in prune thin; do
    "$nature" manage data/stand-classes.json "$plant_actions/$action.json" "$plant_actions/$action.archive" > /dev/null
    "$nature" planning-areas "$plant_actions/$action.archive" 1718972100 "$plant_actions/bounds.json" > "$plant_actions/$action.report.json"
done
ECOSIM_THIN_HASH=$(node -p 'require(process.argv[1]).state_sha256' "$plant_actions/thin.report.json") \
ECOSIM_PRUNE_HASH=$(node -p 'require(process.argv[1]).state_sha256' "$plant_actions/prune.report.json") \
    check_viewer res://tests/world_plant_actions.gd -- --scenario "$PWD/data/stand-classes.json"

node -e '
const fs = require("node:fs");
const s = JSON.parse(fs.readFileSync("data/courtyard-july.json", "utf8"));
s.environment.forcing = s.environment.forcing.slice(0, 1);
const tStart = s.environment.forcing[0].start;
s.environment.forcing[0].end = tStart + 7200;
const t = s.plants[0];
delete t.woody_profile;
t.crown_survey = {
  taxon: "Schinus terebinthifolia",
  source: "Seasonal calendar & crown pruning parity test",
  north_m: 3.0, east_m: 3.0, south_m: 3.0, west_m: 3.0,
  clearance_m: 0.9
};
s.seasonal_calendars = {
  model: "seasonal-calendar",
  entries: [{
    taxon: "Schinus terebinthifolia",
    source: "Almeida & Viani (2020), Itu-SP (CC0)",
    region: "Itu-SP, Brazil",
    observation_years: 2,
    monthly_flowering_pct: [20, 30, 40, 40, 20, 5, 5, 5, 10, 20, 20, 20],
    monthly_fruiting_pct:  [10, 10, 20, 30, 50, 60, 50, 30, 20, 10, 5, 5],
    uncertainty_note: "Two-year restoration record.",
    illustrative_appearance: {
      foliage_rgb: [0.26, 0.44, 0.24],
      flower_rgb: [0.95, 0.92, 0.72],
      fruit_rgb: [0.85, 0.22, 0.22],
      note: "Artist-selected display colours only."
    }
  }]
};
s.events = [{
  at: tStart + 3600,
  sequence: 1,
  action: { kind: "prune_crown", plant: t.id, clearance_m: 2.3 }
}];
fs.writeFileSync(process.argv[1], JSON.stringify(s));
' "$build_dir/seasonal-pruning-godot.json"
check_viewer res://tests/seasonal_and_pruning.gd -- --scenario "$build_dir/seasonal-pruning-godot.json"
check_viewer res://tests/studio_cad_ux.gd
ECOSIM_NATURE_BIN="$(realpath "$nature")" check_viewer res://tests/mcp_and_imports.gd

#!/usr/bin/env node
// Print a synthetic stand for the growth-pace check in check-viewer.sh: twelve tagged
// trees in one 10 m cell, a diameter visit one year before the opening one, and 400 days
// of daily weather with a seasonal cycle. It mirrors the fixture of the unit tests in
// crates/cli/src/site_knowledge.rs. Nothing here is a measurement.
const start = 1_717_200_000;
const prior = start - 365 * 86_400;
const trees = 12;
const forcing = [];
for (let d = 0; d < 400; d++) {
  const season = Math.cos((2 * Math.PI * d) / 365);
  forcing.push({
    start: start + d * 86_400,
    end: start + (d + 1) * 86_400,
    direct_normal_ppfd: 700 + 200 * season,
    diffuse_horizontal_ppfd: 250,
    air: { dry_bulb_k: 289.15 + 6 * season, relative_humidity: 0.65 },
    rain_m: 0.005,
    wind_east_m_s: 2,
    wind_north_m_s: 0,
  });
}
const zeros = '0'.repeat(64);
const scenario = {
  model: 'living-garden',
  step_seconds: 86_400,
  canopy_model: 'layered-canopy',
  environment: {
    schema: 1,
    model: 'synthetic-garden-environment',
    site: { latitude_deg: 40, longitude_deg: 0 },
    grid: { columns: 1, rows: 1, width_m: 10 },
    capacity_m: [0.3],
    initial_water_m: [0.24],
    forcing,
  },
  leaf_response: {
    quantum_yield_mol_co2_per_mol_photons: 0.04,
    gross_capacity_umol_co2_m2_s: 12,
    curvature: 0.75,
    dark_respiration_umol_co2_m2_s: 1,
  },
  water_m3_per_mol_gross_c: 0.0024,
  growth_fraction: 0.65,
  organ_allocation: {
    initial: { leaf_fraction: 0.025, root_fraction: 0.025 },
    growth: { leaf_fraction: 0.25, root_fraction: 0.25 },
    leaf_m2_per_mol_leaf_c: 0.3,
    one_sided_leaf_m2_per_crown_m2: 3,
    wood_maintenance_per_day: 0.00035,
    root_maintenance_per_day: 0.002,
    construction_yield: 0.75,
  },
  allometric_growth: { model: 'allometric-growth', forms: {}, species: [] },
  plants: Array.from({ length: trees }, (_, i) => ({
    id: i + 1,
    form: 'tree',
    east_m: 1 + 0.6 * i,
    north_m: 5,
    height_m: 14 + 0.3 * i,
    structural_mol_c: 8000,
    reserve_mol_c: 800,
  })),
  initial_inventories: [{
    source: 'Synthetic opening census',
    observation_period: 'June 2024',
    projection_sha256: zeros,
    base_scenario_sha256: zeros,
    stems: Array.from({ length: trees }, (_, i) => ({
      plant_id: i + 1,
      stock_id: i + 1,
      tag: `T${i + 1}`,
      taxon: 'Acer saccharum',
      dbh_cm: 20,
      dbh_height_m: 1.3,
      previous_dbh: {
        at_utc_s: prior,
        opening_at_utc_s: start,
        dbh_cm: 19.4 - 0.05 * i,
        dbh_height_m: 1.3,
        source: 'Synthetic prior visit',
        projection_sha256: '1'.repeat(64),
      },
    })),
  }],
  events: [],
};
process.stdout.write(JSON.stringify(scenario));

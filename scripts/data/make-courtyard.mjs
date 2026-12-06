#!/usr/bin/env node
// Build data/courtyard.json, the Courtyard flagship scenario of the roadmap.
//
//   node scripts/data/make-courtyard.mjs [--start YYYY-MM] [--years N] [--forcing-from FILE] [--out FILE]
//
// With no options it writes ten years from January 2014 to data/courtyard.json.
//
// A 30 × 30 m court in Londrina, Paraná, with a two-storey wing to the north and a lower
// wing to the west, fifty plants and ten years of daily weather from NASA POWER
// (MERRA-2 and CERES SYN1deg). The planting is a design, not a survey: positions, stock
// sizes and the soil are assumed. Tree leaf curves are the measured Londrina seedling
// profiles already in data/native-seedlings.json, paired with published mature-size
// allometry (allometric-growth), two-leaf sunlit/shaded canopy (two-leaf-canopy),
// coupled VPD/sapwood physiology (water-energy-physiology), physiological mortality,
// active topsoil + stoichiometric nitrogen limitation with Fabaceae N-fixers, dynamic
// crown plasticity, and multi-order woody branch skeletons.
import fs from 'node:fs';
import path from 'node:path';

const root = path.join(path.dirname(new URL(import.meta.url).pathname), '..');
const option = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i < 0 ? fallback : process.argv[i + 1];
};
const [firstYear, firstMonth] = option("--start", "2014-01").split("-").map(Number);
const YEARS = Number(option("--years", 10));
const forcingFrom = option("--forcing-from", null);
const LAT = -23.31;
const LON = -51.16;
const ELEVATION_M = 585;
const UTC_OFFSET_H = -3;
const PPFD_PER_J = 2.04;

const ymd = (ms) => new Date(ms).toISOString().slice(0, 10).replaceAll('-', '');
let start = Date.UTC(firstYear, firstMonth - 1, 1) - UTC_OFFSET_H * 3600e3;
const end = Date.UTC(firstYear + YEARS, firstMonth - 1, 1) - UTC_OFFSET_H * 3600e3;

// Seconds-weighted integral of the sun's elevation sine over one day (FAO-56 Eq. 21 terms).
function sineSeconds(dayOfYear) {
  const phi = (LAT * Math.PI) / 180;
  const dec = 0.409 * Math.sin((2 * Math.PI * dayOfYear) / 365 - 1.39);
  const sunset = Math.acos(Math.max(-1, Math.min(1, -Math.tan(phi) * Math.tan(dec))));
  const daylight = (2 * sunset * 86400) / (2 * Math.PI);
  const integral = (86400 / Math.PI) * (sunset * Math.sin(phi) * Math.sin(dec) + Math.cos(phi) * Math.cos(dec) * Math.sin(sunset));
  return { daylight, integral };
}

let forcing = [];
let held = 0;
if (forcingFrom) {
  const src = JSON.parse(fs.readFileSync(path.resolve(forcingFrom), 'utf8'));
  forcing = src.environment.forcing;
  start = forcing[0].start * 1000;
} else {
  const url = 'https://power.larc.nasa.gov/api/temporal/daily/point?parameters='
    + 'T2M,RH2M,WS2M,ALLSKY_SFC_SW_DWN,ALLSKY_SFC_SW_DIFF,PRECTOTCORR'
    + `&community=AG&longitude=${LON}&latitude=${LAT}&start=${ymd(start + UTC_OFFSET_H * 3600e3)}&end=${ymd(end + UTC_OFFSET_H * 3600e3 - 86400e3)}&format=CSV`;
  const text = await (await fetch(url)).text();
  const lines = text.slice(text.indexOf('YEAR,')).trim().split(/\r?\n/);
  if (lines[0] !== 'YEAR,DOY,T2M,RH2M,WS2M,ALLSKY_SFC_SW_DWN,ALLSKY_SFC_SW_DIFF,PRECTOTCORR') {
    throw new Error(`unexpected NASA POWER columns: ${lines[0]}`);
  }
  let previous = null;
  for (const [i, line] of lines.slice(1).entries()) {
    let v = line.split(',').map(Number);
    if (v.slice(2).some((x) => x === -999)) {
      if (!previous) throw new Error('first day unavailable');
      v = v.map((x, k) => (x === -999 ? previous[k] : x));
      held++;
    }
    previous = v;
    const [, doy, airC, humidity, wind, global, diffuseRaw, rain] = v;
    const diffuse = Math.min(diffuseRaw, global);
    const { daylight, integral } = sineSeconds(doy);
    // Hold diffuse light and the beam constant through daylight so that the day's
    // horizontal energy equals the measured total.
    const diffuseW = (diffuse * 1e6) / daylight;
    const beamW = ((global - diffuse) * 1e6) / integral;
    const at = start / 1000 + i * 86400;
    forcing.push({
      start: at,
      end: at + 86400,
      direct_normal_ppfd: +(beamW * PPFD_PER_J).toFixed(1),
      diffuse_horizontal_ppfd: +(diffuseW * PPFD_PER_J).toFixed(1),
      air: { dry_bulb_k: +(airC + 273.15).toFixed(2), relative_humidity: +(Math.min(humidity, 100) / 100).toFixed(4) },
      rain_m: +(rain / 1000).toFixed(5),
      wind_east_m_s: wind,
      wind_north_m_s: 0,
    });
  }
  if (forcing.at(-1).end !== end / 1000) throw new Error('weather does not cover ten whole years');
}

// Deterministic PRNG for multi-order botanical branch skeletons (normalized to height 1.0).
function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a |= 0; a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function round3(v) {
  return [
    +v[0].toFixed(4),
    +v[1].toFixed(4),
    +Math.max(0.02, v[2]).toFixed(4),
  ];
}

function generateTreeSkeleton({ seed, boleTop, crownRadius, primaries, secondaries, twigs, spreadBias, lean }) {
  const rand = mulberry32(seed);
  const nodes = [{ parent: null, east_north_up_m: [0, 0, 0] }];
  const addNode = (parent, pos) => {
    const p = nodes[parent].east_north_up_m;
    const next = round3(pos);
    if (next[0] === p[0] && next[1] === p[1] && next[2] === p[2]) {
      next[2] = +(next[2] + 0.01).toFixed(4);
    }
    nodes.push({ parent, east_north_up_m: next });
    return nodes.length - 1;
  };

  // Gently curving trunk rising into the central leader inside the crown.
  const trunkSteps = 5;
  const trunkTop = 0.72;
  const trunkIds = [0];
  let cur = [0, 0, 0];
  const leanAz = rand() * Math.PI * 2;
  for (let i = 1; i <= trunkSteps; i++) {
    const t = i / trunkSteps;
    const wobble = (rand() - 0.5) * 0.018;
    cur = [
      Math.cos(leanAz) * lean * t * t + wobble,
      Math.sin(leanAz) * lean * t * t + (rand() - 0.5) * 0.018,
      trunkTop * t,
    ];
    trunkIds.push(addNode(trunkIds[trunkIds.length - 1], cur));
  }

  const goldenAngle = 2.399963229728653;
  const baseAz = rand() * Math.PI * 2;

  // Helper: grow a forked sub-branch recursively for orders 2 and 3.
  const growSubBranches = (parentIdx, origin, az, elev, len, order) => {
    const count = order === 2 ? secondaries : twigs;
    for (let k = 0; k < count; k++) {
      const fan = count === 1 ? 0 : (k / (count - 1) - 0.5) * 2;
      const subAz = az + fan * (order === 2 ? 0.58 : 0.72) + (rand() - 0.5) * 0.24;
      const subElev = Math.max(0.12, Math.min(1.28, elev + (order === 2 ? 0.14 : 0.08) + (rand() - 0.5) * 0.22));
      const subLen = len * (0.62 + rand() * 0.24);
      const tip = [
        origin[0] + Math.cos(subAz) * Math.cos(subElev) * subLen,
        origin[1] + Math.sin(subAz) * Math.cos(subElev) * subLen,
        origin[2] + Math.sin(subElev) * subLen,
      ];
      const idx = addNode(parentIdx, tip);
      if (order === 2) {
        growSubBranches(idx, tip, subAz, subElev, subLen, 3);
      }
    }
  };

  // Primary scaffold limbs distributed along the upper bole.
  for (let i = 0; i < primaries; i++) {
    const frac = primaries === 1 ? 0.5 : i / (primaries - 1);
    const attachZ = boleTop + frac * (trunkTop - boleTop);
    // Attach to nearest trunk node at or below attachZ.
    let trunkIdx = 1;
    for (let j = 1; j < trunkIds.length; j++) {
      if (nodes[trunkIds[j]].east_north_up_m[2] <= attachZ + 0.06) trunkIdx = trunkIds[j];
    }
    const startPos = nodes[trunkIdx].east_north_up_m;
    const az = baseAz + i * goldenAngle + (rand() - 0.5) * 0.25;
    // Lower branches spread wider; upper branches ascend steeper.
    const elev = spreadBias + frac * 0.42 + (rand() - 0.5) * 0.14;
    const len = crownRadius * (0.62 + 0.34 * (1 - 0.45 * frac) + (rand() - 0.5) * 0.1);
    // Mid-joint for organic curve on primary bough.
    const midPos = [
      startPos[0] + Math.cos(az) * Math.cos(elev * 0.92) * len * 0.52,
      startPos[1] + Math.sin(az) * Math.cos(elev * 0.92) * len * 0.52,
      startPos[2] + Math.sin(elev * 0.92) * len * 0.52,
    ];
    const midIdx = addNode(trunkIdx, midPos);
    const endPos = [
      midPos[0] + Math.cos(az + (rand() - 0.5) * 0.18) * Math.cos(elev + 0.08) * len * 0.52,
      midPos[1] + Math.sin(az + (rand() - 0.5) * 0.18) * Math.cos(elev + 0.08) * len * 0.52,
      midPos[2] + Math.sin(elev + 0.08) * len * 0.52,
    ];
    const endIdx = addNode(midIdx, endPos);
    // Side fork from mid-limb + crown twigs from end of primary limb.
    growSubBranches(midIdx, midPos, az + (i % 2 === 0 ? 0.65 : -0.65), elev + 0.12, len * 0.44, 3);
    growSubBranches(endIdx, endPos, az, elev, len * 0.52, 2);
  }

  // Crown apex cluster rising from trunk top to ~1.0.
  const apexBaseIdx = trunkIds[trunkIds.length - 1];
  const apexBase = nodes[apexBaseIdx].east_north_up_m;
  for (let i = 0; i < 3; i++) {
    const az = baseAz + (i + 0.4) * (Math.PI * 2 / 3) + (rand() - 0.5) * 0.3;
    const elev = 0.85 + rand() * 0.28;
    const len = 0.22 + rand() * 0.06;
    const tip = [
      apexBase[0] + Math.cos(az) * Math.cos(elev) * len,
      apexBase[1] + Math.sin(az) * Math.cos(elev) * len,
      apexBase[2] + Math.sin(elev) * len,
    ];
    const idx = addNode(apexBaseIdx, tip);
    growSubBranches(idx, tip, az, elev - 0.12, len * 0.55, 3);
  }

  // Normalize all node coordinates so maximum height is exactly 1.0000.
  const maxZ = Math.max(...nodes.map((n) => n.east_north_up_m[2]));
  for (const n of nodes) {
    if (n.parent === null) continue;
    n.east_north_up_m = [
      +(n.east_north_up_m[0] / maxZ).toFixed(4),
      +(n.east_north_up_m[1] / maxZ).toFixed(4),
      +(n.east_north_up_m[2] / maxZ).toFixed(4),
    ];
  }
  return nodes;
}

const woodyArchitecture = {
  model: 'woody-specimen-architecture',
  seed: 20140101,
  profiles: {
    1: {
      taxon: 'Trema micranthum / Heliocarpus americanus (spreading pioneer crown)',
      source: 'Procedural multi-order branching architecture following Hallé-Oldeman Rauh/Troll pioneer crown proportions.',
      support: 'Normalized height-1.0 multi-order scaffold (trunk, primary limbs, secondary forks, terminal twigs).',
      exemplars: [
        {
          label: 'spreading-pioneer-a',
          nodes: generateTreeSkeleton({ seed: 101, boleTop: 0.33, crownRadius: 0.46, primaries: 6, secondaries: 2, twigs: 2, spreadBias: 0.36, lean: 0.035 }),
        },
        {
          label: 'spreading-pioneer-b',
          nodes: generateTreeSkeleton({ seed: 102, boleTop: 0.36, crownRadius: 0.44, primaries: 6, secondaries: 2, twigs: 2, spreadBias: 0.40, lean: 0.04 }),
        },
      ],
    },
    2: {
      taxon: 'Cariniana estrellensis / Cabralea canjerana / Dahlstedtia muehlbergiana (Atlantic Forest canopy crown)',
      source: 'Procedural multi-order branching architecture for Atlantic Forest semideciduous canopy trees.',
      support: 'Normalized height-1.0 multi-order scaffold with taller clear bole and rounded upper dome.',
      exemplars: [
        {
          label: 'canopy-dome-a',
          nodes: generateTreeSkeleton({ seed: 201, boleTop: 0.42, crownRadius: 0.39, primaries: 7, secondaries: 2, twigs: 2, spreadBias: 0.48, lean: 0.025 }),
        },
        {
          label: 'canopy-dome-b',
          nodes: generateTreeSkeleton({ seed: 202, boleTop: 0.40, crownRadius: 0.41, primaries: 7, secondaries: 2, twigs: 2, spreadBias: 0.44, lean: 0.03 }),
        },
      ],
    },
    3: {
      taxon: 'Cecropia pachystachya (candelabra pioneer crown)',
      source: 'Procedural candelabra branching architecture for Cecropia pachystachya (Hallé-Oldeman Rauh model).',
      support: 'Normalized height-1.0 straight bole with ascending candelabra primary branches.',
      exemplars: [
        {
          label: 'candelabra-a',
          nodes: generateTreeSkeleton({ seed: 301, boleTop: 0.48, crownRadius: 0.37, primaries: 5, secondaries: 2, twigs: 2, spreadBias: 0.56, lean: 0.02 }),
        },
        {
          label: 'candelabra-b',
          nodes: generateTreeSkeleton({ seed: 302, boleTop: 0.46, crownRadius: 0.38, primaries: 5, secondaries: 2, twigs: 2, spreadBias: 0.52, lean: 0.025 }),
        },
      ],
    },
  },
};

const seedlings = JSON.parse(fs.readFileSync(path.join(root, 'data', 'native-seedlings.json')));

// Soil columns are 2 m wide. Roots draw on the surface layer and the layer below.
const roots = [
  { east_cells: 0, north_cells: 0, layer: 0, parts: 3 },
  { east_cells: 0, north_cells: 0, layer: 1, parts: 7 },
];
const plants = [];
const add = (form, east, north, height, carbon, extra = {}) => plants.push({
  id: plants.length + 1, form, east_m: east, north_m: north, height_m: height,
  structural_mol_c: carbon, reserve_mol_c: +(0.12 * carbon).toFixed(3), roots, ...extra,
});
// Six specimen trees with multi-order woody architecture and measured Londrina leaf profiles.
// Sizes represent established transplanted nursery stock (~4.5–7 m tall) on planting day.
for (const [east, north, height, carbon, leafProfile, woodyProfile] of [
  [6, 22, 6.5, 320, 1, 1],   // Trema micranthum
  [15, 23, 5.5, 210, 3, 3],  // Cecropia pachystachya
  [24, 22, 7.0, 380, 6, 1],  // Heliocarpus americanus
  [5, 9, 5.0, 190, 4, 2],    // Cabralea canjerana
  [15, 7, 6.0, 280, 2, 2],   // Cariniana estrellensis
  [25, 9, 4.5, 160, 7, 2],   // Dahlstedtia muehlbergiana
]) {
  add('tree', east, north, height, carbon, { woody_profile: woodyProfile, leaf_profile: leafProfile });
}
// Six palms along the west wing.
for (let i = 0; i < 6; i++) add('palm', 2.5, 4 + i * 4.4, 3 + (i % 3) * 0.4, 48);
// Two planted beds of herbs and climbers beside the central lawn.
for (let i = 0; i < 8; i++) add('sunflower', 10 + (i % 4) * 1.1, 14.6 + Math.floor(i / 4) * 1.0, 1.1, 1.2);
for (let i = 0; i < 6; i++) add('bean', 18 + (i % 3) * 1.1, 14.6 + Math.floor(i / 3) * 1.0, 1.4, 1.5);
for (let i = 0; i < 8; i++) add('sensitive', 10 + (i % 4) * 1.1, 17.4 + Math.floor(i / 4) * 0.9, 0.4, 0.45);
// A lawn of grass tufts in the open centre.
for (let i = 0; i < 16; i++) add('grass', 20.5 + (i % 4) * 1.7, 2.5 + Math.floor(i / 4) * 1.6, 0.3, 0.35);

const speciesLibrary = JSON.parse(
  fs.readFileSync(path.join(root, 'data', 'species-library.json'), 'utf8'),
);
const tplById = Object.fromEntries(
  speciesLibrary.entries.map((e) => [e.id, e.biology_template]),
);

const cells = 15 * 15;
const scenario = {
  model: 'living-garden',
  step_seconds: 3600,
  environment: {
    schema: 1,
    model: 'synthetic-garden-environment',
    site: { latitude_deg: LAT, longitude_deg: LON },
    grid: { columns: 15, rows: 15, width_m: 2 },
    capacity_m: Array(cells).fill(0.025),
    initial_water_m: Array(cells).fill(0.02),
    forcing_source: undefined,
    geometry: {
      model: 'site-beam-visibility',
      provenance: 'Designed court: a 9 m wing along the north side and a 6 m wing along the west side. Dimensions are assumed.',
      buildings: [
        { min_enu_m: [-8, 30, 0], max_enu_m: [30, 38, 9] },
        { min_enu_m: [-8, 0, 0], max_enu_m: [0, 30, 6] },
      ],
    },
    forcing,
  },
  leaf_response: seedlings.leaf_response,
  water_m3_per_mol_gross_c: seedlings.water_m3_per_mol_gross_c,
  growth_fraction: seedlings.growth_fraction,
  organ_allocation: {
    initial: { leaf_fraction: 0.14, root_fraction: 0.16 },
    growth: { leaf_fraction: 0.25, root_fraction: 0.25 },
    leaf_m2_per_mol_leaf_c: 0.40,
    one_sided_leaf_m2_per_crown_m2: 3.0,
    wood_maintenance_per_day: 0.00035,
    root_maintenance_per_day: 0.0020,
    construction_yield: 0.75,
  },
  allometric_growth: {
    model: 'allometric-growth',
    forms: {
      palm: {
        max_height_m: 10.0,
        max_leaf_area_m2: 18.0,
        height_exponent: 0.33,
        leaf_area_exponent: 1.50,
        root_to_leaf_ratio: 0.65,
        leaf_turnover_per_day: 0.0015,
        root_turnover_per_day: 0.0020,
        max_reserve_fraction: 0.25,
        stem_wood_scale_mol_c: tplById['euterpe-edulis'].stem_wood_scale_mol_c,
        biomechanical_height_exponent: tplById['euterpe-edulis'].biomechanical_height_exponent,
      },
    },
    species: [
      {
        leaf_profile: 1,
        taxon: 'Trema micranthum (L.) Blume',
        source: 'Lorenzi, Árvores Brasileiras (mature height 8–15 m); species-library v4 template',
        max_height_m: 14.0,
        max_leaf_area_m2: 65.0,
        height_exponent: 0.30,
        leaf_area_exponent: 1.85,
        root_to_leaf_ratio: 0.80,
        leaf_turnover_per_day: 0.0022,
        root_turnover_per_day: 0.0020,
        max_reserve_fraction: 0.25,
        stem_wood_scale_mol_c: tplById['trema-micranthum'].stem_wood_scale_mol_c,
        biomechanical_height_exponent: tplById['trema-micranthum'].biomechanical_height_exponent,
      },
      {
        leaf_profile: 2,
        taxon: 'Cariniana estrellensis (Raddi) Kuntze',
        source: 'Carvalho, Espécies Arbóreas Brasileiras (mature height 20–35 m); species-library v4 template',
        max_height_m: 28.0,
        max_leaf_area_m2: 140.0,
        height_exponent: 0.30,
        leaf_area_exponent: 1.85,
        root_to_leaf_ratio: 0.80,
        leaf_turnover_per_day: 0.0015,
        root_turnover_per_day: 0.0018,
        max_reserve_fraction: 0.25,
        stem_wood_scale_mol_c: tplById['cariniana-estrellensis'].stem_wood_scale_mol_c,
        biomechanical_height_exponent: tplById['cariniana-estrellensis'].biomechanical_height_exponent,
      },
      {
        leaf_profile: 3,
        taxon: 'Cecropia pachystachya Trécul',
        source: 'Lorenzi, Árvores Brasileiras (mature height 6–14 m); species-library v4 template',
        max_height_m: 12.0,
        max_leaf_area_m2: 45.0,
        height_exponent: 0.32,
        leaf_area_exponent: 1.75,
        root_to_leaf_ratio: 0.70,
        leaf_turnover_per_day: 0.0028,
        root_turnover_per_day: 0.0022,
        max_reserve_fraction: 0.25,
        stem_wood_scale_mol_c: tplById['cecropia-pachystachya'].stem_wood_scale_mol_c,
        biomechanical_height_exponent: tplById['cecropia-pachystachya'].biomechanical_height_exponent,
      },
      {
        leaf_profile: 4,
        taxon: 'Cabralea canjerana (Vell.) Mart.',
        source: 'Carvalho, Espécies Arbóreas Brasileiras (mature height 15–22 m); species-library v4 template',
        max_height_m: 20.0,
        max_leaf_area_m2: 110.0,
        height_exponent: 0.30,
        leaf_area_exponent: 1.85,
        root_to_leaf_ratio: 0.80,
        leaf_turnover_per_day: 0.0016,
        root_turnover_per_day: 0.0018,
        max_reserve_fraction: 0.25,
        stem_wood_scale_mol_c: tplById['cabralea-canjerana'].stem_wood_scale_mol_c,
        biomechanical_height_exponent: tplById['cabralea-canjerana'].biomechanical_height_exponent,
      },
      {
        leaf_profile: 6,
        taxon: 'Heliocarpus americanus L.',
        source: 'Lorenzi, Árvores Brasileiras (mature height 12–18 m); species-library v4 template',
        max_height_m: 16.0,
        max_leaf_area_m2: 80.0,
        height_exponent: 0.30,
        leaf_area_exponent: 1.85,
        root_to_leaf_ratio: 0.75,
        leaf_turnover_per_day: 0.0022,
        root_turnover_per_day: 0.0020,
        max_reserve_fraction: 0.25,
        stem_wood_scale_mol_c: tplById['heliocarpus-americanus'].stem_wood_scale_mol_c,
        biomechanical_height_exponent: tplById['heliocarpus-americanus'].biomechanical_height_exponent,
      },
      {
        leaf_profile: 7,
        taxon: 'Dahlstedtia muehlbergiana',
        source: 'Carvalho, Espécies Arbóreas Brasileiras (mature height 14–22 m); species-library v4 template',
        max_height_m: 18.0,
        max_leaf_area_m2: 95.0,
        height_exponent: 0.30,
        leaf_area_exponent: 1.85,
        root_to_leaf_ratio: 0.80,
        leaf_turnover_per_day: 0.0018,
        root_turnover_per_day: 0.0020,
        max_reserve_fraction: 0.25,
        stem_wood_scale_mol_c: tplById['dahlstedtia-muehlbergiana'].stem_wood_scale_mol_c,
        biomechanical_height_exponent: tplById['dahlstedtia-muehlbergiana'].biomechanical_height_exponent,
      },
    ],
  },
  canopy_model: 'two-leaf-canopy',
  soil_profile: {
    surface_thickness_m: 0.1,
    lower: [{ thickness_m: 0.9, capacity_m: Array(cells).fill(0.225), initial_water_m: Array(cells).fill(0.18) }],
  },
  topsoil_turnover: {
    model: 'active-topsoil-turnover',
    provenance: 'Assumed fertile Londrina Red Latosol topsoil organic C/N pool (~1.2 kg C/m² and ~100 g N/m² in top 0.10 m) for stoichiometric N cycling.',
    surface_depth_m: 0.1,
    reference_temperature_k: 293.15,
    per_day_at_reference: 0.0005,
    q10: 2.0,
    detritus: {
      nonwoody_per_day_at_reference: 0.012,
      wood_per_day_at_reference: 0.0015,
      retained_c_fraction: 0.35,
    },
    cells: Array.from({ length: cells }, (_, cell) => ({
      cell,
      active_mol_c: 400,
      organic_mg_n: 400000,
    })),
  },
  leaf_profiles: seedlings.leaf_profiles,
  woody_architecture: woodyArchitecture,
  water_energy_physiology: {
    model: 'water-energy-physiology',
    provenance: 'Default `water-energy-physiology` parameters (crates/engine/src/plant/physiology.rs) at the elevation of Londrina.',
    elevation_m: ELEVATION_M,
  },
  physiological_mortality: {
    model: 'physiological-mortality',
    provenance: 'Courtyard preset: carbon starvation, hydraulic failure, and subtropical Londrina frost thresholds.',
    starvation_kill_days: 30.0,
    hydraulic_kill_days: 45.0,
    dieback_fraction: 0.35,
    frost_damage_c: -2.0,
    frost_kill_c: -6.0,
  },
  nitrogen_limitation: {
    model: 'nitrogen-limitation',
    provenance: 'Courtyard preset: stoichiometric root N uptake paired with Fabaceae symbiotic N fixation (Dahlstedtia, Phaseolus, Mimosa).',
    fixers: [
      { leaf_profile: 7, mg_n_per_mol_c_assimilated: 180.0 },
      { form: 'bean', mg_n_per_mol_c_assimilated: 180.0 },
      { form: 'sensitive', mg_n_per_mol_c_assimilated: 180.0 },
    ],
  },
  crown_plasticity: {
    model: 'crown-plasticity',
    provenance: 'Courtyard preset: dynamic pruned crown regrowth, north/west building clearance, neighbour crown-shyness, and shade slenderness.',
    wall_clearance_m: 0.35,
    neighbour_gap_m: 0.25,
    shade_avoidance_strength: 0.25,
  },
  plants,
  events: [],
};
const out = path.resolve(option("--out", path.join(root, 'data', 'courtyard.json')));
fs.writeFileSync(out, JSON.stringify(scenario));
console.log(`${out}: ${plants.length} plants, ${forcing.length} days from ${ymd(start)} (${held} held), ${(fs.statSync(out).size / 1e6).toFixed(2)} MB, start ${start / 1000}`);

#!/usr/bin/env node
// Curate sapling ingrowth of remeasured, undisturbed forest-inventory plots in six regions
// from the USFS FIA DataMart, for the establishment test of the cohort clock (roadmap A9).
//
// Source: https://apps.fs.usda.gov/fia/datamart/CSV/ (STATE_PLOT, STATE_COND, STATE_TREE,
// STATE_SEEDLING, REF_SPECIES). Public plot coordinates are perturbed by the Forest Service.
//
// A plot enters under the rules of `fetch-fia-stands.mjs`: three consecutive visits of the
// national design three to ten years apart, the last no later than 2025, and at the last
// two visits one forested condition of natural origin over the whole plot with no recorded
// disturbance or treatment. A plot with a cut stem at the last visit is dropped. Every
// eligible plot is kept. For Vermont, West Virginia and South Carolina that is the plot set
// of `data/sites/fia-stands/`, with the same split.
//
// Ingrowth is a live stem of 2.54 to 12.69 cm diameter at a visit that had no live record of
// 2.54 cm or more at the visit before. Such stems are tallied on the four microplots only
// (54 m2 in all), so one stem stands for 185 stems/ha. Stems the crew reconciled as missed
// at the visit before or as a procedural change (RECONCILECD 3, 4, 7, 8) are left out.
//
// Usage: node scripts/data/fetch-fia-ingrowth.mjs [CACHE_DIR]
//   CACHE_DIR holds the raw state tables between runs. Missing tables are downloaded; the
//   six tree tables total about 2.1 GB.
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import { pipeline } from 'node:stream/promises';
import { Readable } from 'node:stream';

const root = path.join(path.dirname(new URL(import.meta.url).pathname), '..');
const outDir = path.join(root, 'data', 'sites', 'fia-ingrowth');
const cache = process.argv[2] ?? path.join(os.tmpdir(), 'fia-datamart-cache');
fs.mkdirSync(outDir, { recursive: true });
fs.mkdirSync(cache, { recursive: true });

const BASE = 'https://apps.fs.usda.gov/fia/datamart/CSV';
// `development` regions shaped the rule; `transfer` regions were not looked at before the
// protocol was frozen. Weather of the first three is that of `data/sites/fia-trees/`.
const STATES = [
  { state: 'VT', role: 'development' },
  { state: 'WV', role: 'development' },
  { state: 'SC', role: 'development' },
  { state: 'ME', role: 'transfer' },
  { state: 'MO', role: 'transfer' },
  { state: 'MS', role: 'transfer' },
];
const INCH_TO_CM = 2.54;
const FT_TO_M = 0.3048;
const LB_TO_KG = 0.45359237;
const PER_ACRE_TO_PER_HA = 2.4710538147;
const MIN_DIA_IN = 1.0;
const SAPLING_MAX_DIA_IN = 5.0;
const WEATHER_END_YEAR = 2025;
const GUILDS = [
  'beech_sugar_maple_tolerant', 'birch_tulip_pioneer', 'oak_hickory', 'other_conifer',
  'pitch_yellow_pine', 'red_maple_sweetgum',
];

const sha256 = (text) => crypto.createHash('sha256').update(text).digest('hex');

function fnv1a(text) {
  let h = 2166136261 >>> 0;
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 16777619) >>> 0;
  }
  return h;
}

function parseCsvLine(line) {
  const fields = [];
  let cur = '';
  let quoted = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (quoted) {
      if (ch === '"' && line[i + 1] === '"') {
        cur += '"';
        i++;
      } else if (ch === '"') {
        quoted = false;
      } else {
        cur += ch;
      }
    } else if (ch === '"') {
      quoted = true;
    } else if (ch === ',') {
      fields.push(cur);
      cur = '';
    } else {
      cur += ch;
    }
  }
  fields.push(cur);
  return fields;
}

async function table(name) {
  const file = path.join(cache, `${name}.csv`);
  if (!fs.existsSync(file)) {
    const response = await fetch(`${BASE}/${name}.csv`);
    if (!response.ok) throw new Error(`${name}: HTTP ${response.status}`);
    const partial = `${file}.part`;
    await pipeline(Readable.fromWeb(response.body), fs.createWriteStream(partial));
    fs.renameSync(partial, file);
  }
  return file;
}

// Calls `row(get)` for every record; `get(column)` returns the field as a string.
async function scan(name, columns, row) {
  const lines = readline.createInterface({ input: fs.createReadStream(await table(name)) });
  let index = null;
  for await (const line of lines) {
    if (!line) continue;
    const fields = parseCsvLine(line);
    if (!index) {
      index = Object.fromEntries(columns.map((c) => [c, fields.indexOf(c)]));
      const missing = columns.filter((c) => index[c] < 0);
      if (missing.length) throw new Error(`${name}: missing columns ${missing.join(', ')}`);
      continue;
    }
    row((column) => fields[index[column]] ?? '');
  }
}

const number = (text) => (text === '' ? null : Number(text));
const zero = (text) => text === '' || Number(text) === 0;

function decimalYear(year, month, day) {
  const start = Date.UTC(year, 0, 1);
  const end = Date.UTC(year + 1, 0, 1);
  return year + (Date.UTC(year, month - 1, day) - start) / (end - start);
}

// The six guilds of the New Jersey succession archive (`fetch-fia-inventory.mjs`).
function classifyGuild(spcd, meta) {
  const genus = (meta?.genus || '').toLowerCase();
  if (meta?.softwood) {
    if (genus === 'pinus' && spcd !== 129) return 'pitch_yellow_pine';
    return 'other_conifer';
  }
  if (genus === 'quercus' || genus === 'carya') return 'oak_hickory';
  if (spcd === 316 || genus === 'liquidambar' || genus === 'nyssa') return 'red_maple_sweetgum';
  if (['liriodendron', 'betula', 'populus', 'prunus', 'sassafras', 'robinia', 'ailanthus']
    .includes(genus)) {
    return 'birch_tulip_pioneer';
  }
  return 'beech_sugar_maple_tolerant';
}

const speciesRef = new Map();
await scan(
  'REF_SPECIES',
  ['SPCD', 'GENUS', 'SFTWD_HRDWD', 'CARBON_RATIO_LIVE'],
  (get) => {
    speciesRef.set(Math.round(Number(get('SPCD'))), {
      genus: get('GENUS'),
      softwood: get('SFTWD_HRDWD') === 'S',
      carbonRatio: Number(get('CARBON_RATIO_LIVE')) || 0.47,
    });
  },
);

const plotRows = [];
const guildRows = [];
const summary = {};

for (const { state, role } of STATES) {
  const visits = new Map();
  await scan(
    `${state}_PLOT`,
    ['CN', 'PREV_PLT_CN', 'STATECD', 'UNITCD', 'COUNTYCD', 'PLOT', 'PLOT_STATUS_CD',
      'MEASYEAR', 'MEASMON', 'MEASDAY', 'DESIGNCD', 'LAT', 'LON', 'ELEV', 'QA_STATUS'],
    (get) => {
      if (get('PLOT_STATUS_CD') !== '1' || get('DESIGNCD') !== '1' || get('QA_STATUS') !== '1') {
        return;
      }
      const [year, month, day] = [get('MEASYEAR'), get('MEASMON'), get('MEASDAY')].map(Number);
      if (!(year >= 1999) || !(month >= 1) || !(day >= 1)) return;
      visits.set(get('CN'), {
        cn: get('CN'),
        previous: get('PREV_PLT_CN'),
        id: [get('STATECD'), get('UNITCD'), get('COUNTYCD'), get('PLOT')].join('-'),
        year,
        at: decimalYear(year, month, day),
        latitude: number(get('LAT')),
        longitude: number(get('LON')),
        elevationFt: number(get('ELEV')),
      });
    },
  );

  const conditions = new Map();
  await scan(
    `${state}_COND`,
    ['PLT_CN', 'COND_STATUS_CD', 'CONDPROP_UNADJ', 'STDORGCD', 'STDAGE', 'FORTYPCD',
      'SITECLCD', 'DSTRBCD1', 'DSTRBCD2', 'DSTRBCD3', 'TRTCD1', 'TRTCD2', 'TRTCD3'],
    (get) => {
      if (!visits.has(get('PLT_CN'))) return;
      const list = conditions.get(get('PLT_CN')) ?? [];
      list.push({
        whole: get('COND_STATUS_CD') === '1' && Number(get('CONDPROP_UNADJ')) === 1,
        natural: zero(get('STDORGCD')),
        quiet: ['DSTRBCD1', 'DSTRBCD2', 'DSTRBCD3', 'TRTCD1', 'TRTCD2', 'TRTCD3']
          .every((c) => zero(get(c))),
        standAge: number(get('STDAGE')),
        forestType: get('FORTYPCD'),
        siteClass: get('SITECLCD'),
      });
      conditions.set(get('PLT_CN'), list);
    },
  );
  const eligible = (cn) => {
    const list = conditions.get(cn);
    return list?.length === 1 && list[0].whole && list[0].natural && list[0].quiet
      ? list[0]
      : null;
  };

  const chains = new Map();
  for (const last of visits.values()) {
    const middle = visits.get(last.previous);
    const first = middle && visits.get(middle.previous);
    if (!first || last.year > WEATHER_END_YEAR || !eligible(last.cn) || !eligible(middle.cn)) {
      continue;
    }
    const interval = last.at - middle.at;
    const before = middle.at - first.at;
    if (interval < 3 || interval > 10 || before < 3 || before > 10) continue;
    const held = chains.get(last.id);
    if (!held || held.last.at < last.at) chains.set(last.id, { first, middle, last });
  }
  const wanted = new Map();
  for (const [id, chain] of chains) {
    for (const visitRole of ['first', 'middle', 'last']) {
      wanted.set(chain[visitRole].cn, { id, role: visitRole });
    }
  }

  // Per plot and visit: totals and guild sums of live stems; live record ids for matching.
  const stats = new Map();
  const blankGuild = () => ({
    stems: 0, saplings: 0, agb: 0, bg: 0, foliage: 0, basal: 0, seedlings: 0, ingrowth: 0,
    ingrowthC: 0,
  });
  const blank = () => ({ agb: 0, stems: 0, basal: 0, cut: 0, guilds: new Map() });
  const guildOf = (st, guild) => {
    const g = st.guilds.get(guild) ?? blankGuild();
    st.guilds.set(guild, g);
    return g;
  };
  const stat = (id, visitRole) => {
    const key = `${id}:${visitRole}`;
    const st = stats.get(key) ?? blank();
    stats.set(key, st);
    return st;
  };
  const liveAt = { first: new Set(), middle: new Set() };
  const entrants = [];
  const reconcile = {};
  await scan(
    `${state}_TREE`,
    ['CN', 'PLT_CN', 'PREV_TRE_CN', 'STATUSCD', 'SPCD', 'DIA', 'TPA_UNADJ', 'CARBON_AG',
      'CARBON_BG', 'DRYBIO_FOLIAGE', 'RECONCILECD'],
    (get) => {
      const visit = wanted.get(get('PLT_CN'));
      if (!visit) return;
      const st = stat(visit.id, visit.role);
      const status = get('STATUSCD');
      if (status === '3' && visit.role === 'last') st.cut += 1;
      const perHa = Number(get('TPA_UNADJ')) * PER_ACRE_TO_PER_HA;
      const diaIn = Number(get('DIA'));
      const spcd = Math.round(Number(get('SPCD')));
      const meta = speciesRef.get(spcd);
      const agb = (Number(get('CARBON_AG')) || 0) * LB_TO_KG * perHa / 1000;
      if (!(perHa > 0) || status !== '1' || !(diaIn >= MIN_DIA_IN) || !(agb > 0)) return;
      const guild = classifyGuild(spcd, meta);
      const g = guildOf(st, guild);
      const basal = Math.PI * (diaIn * INCH_TO_CM / 200) ** 2 * perHa;
      st.agb += agb;
      st.stems += perHa;
      st.basal += basal;
      g.stems += perHa;
      g.agb += agb;
      g.bg += (Number(get('CARBON_BG')) || 0) * LB_TO_KG * perHa / 1000;
      g.foliage += (Number(get('DRYBIO_FOLIAGE')) || 0) * (meta?.carbonRatio ?? 0.47)
        * LB_TO_KG * perHa / 1000;
      g.basal += basal;
      if (diaIn < SAPLING_MAX_DIA_IN) g.saplings += perHa;
      if (visit.role !== 'last') liveAt[visit.role].add(get('CN'));
      if (visit.role !== 'first' && diaIn < SAPLING_MAX_DIA_IN) {
        entrants.push({
          id: visit.id, role: visit.role, previous: get('PREV_TRE_CN'), guild, perHa, agb,
          reconcile: get('RECONCILECD'),
        });
      }
    },
  );
  for (const e of entrants) {
    const before = e.role === 'last' ? liveAt.middle : liveAt.first;
    if (e.previous && before.has(e.previous)) continue;
    const code = e.reconcile === '' ? 'blank' : String(Math.round(Number(e.reconcile)));
    reconcile[code] = (reconcile[code] ?? 0) + 1;
    if (['3', '4', '7', '8'].includes(code)) continue;
    const g = guildOf(stat(e.id, e.role), e.guild);
    g.ingrowth += e.perHa;
    g.ingrowthC += e.agb;
  }

  // Seedlings: stems under 2.54 cm diameter counted by species on the microplots.
  await scan(
    `${state}_SEEDLING`,
    ['PLT_CN', 'SPCD', 'TPA_UNADJ'],
    (get) => {
      const visit = wanted.get(get('PLT_CN'));
      if (!visit) return;
      const perHa = Number(get('TPA_UNADJ')) * PER_ACRE_TO_PER_HA;
      if (!(perHa > 0)) return;
      const spcd = Math.round(Number(get('SPCD')));
      guildOf(stat(visit.id, visit.role), classifyGuild(spcd, speciesRef.get(spcd)))
        .seedlings += perHa;
    },
  );

  const counts = { role, development: 0, held_out: 0, reconcile_codes_of_new_saplings: reconcile };
  let latitudeSum = 0;
  let longitudeSum = 0;
  let placed = 0;
  const sum = (st, field) => [...st.guilds.values()].reduce((s, g) => s + g[field], 0);
  for (const [id, chain] of [...chains].sort((a, b) => (a[0] < b[0] ? -1 : 1))) {
    const [s0, s1, s2] = ['first', 'middle', 'last'].map((r) => stats.get(`${id}:${r}`));
    if (!s0 || !s1 || !s2 || !(s1.agb > 0) || !(s0.agb > 0) || s2.cut > 0) continue;
    const split = fnv1a(id) % 2 === 0 ? 'development' : 'held_out';
    counts[split] += 1;
    latitudeSum += chain.middle.latitude;
    longitudeSum += chain.middle.longitude;
    placed += 1;
    const cond = eligible(chain.middle.cn);
    plotRows.push([
      state, role, id, split,
      chain.middle.latitude.toFixed(4), chain.middle.longitude.toFixed(4),
      ((chain.middle.elevationFt ?? 0) * FT_TO_M).toFixed(0),
      chain.first.at.toFixed(3), chain.middle.at.toFixed(3), chain.last.at.toFixed(3),
      cond.standAge ?? '', cond.forestType,
      s1.agb.toFixed(4), s2.agb.toFixed(4), s1.stems.toFixed(2), s2.stems.toFixed(2),
      s1.basal.toFixed(4),
      sum(s1, 'saplings').toFixed(2), sum(s1, 'seedlings').toFixed(2),
      sum(s2, 'seedlings').toFixed(2), sum(s1, 'ingrowth').toFixed(2),
      sum(s2, 'ingrowth').toFixed(2), sum(s2, 'ingrowthC').toFixed(4),
    ].join(','));
    for (const guild of GUILDS) {
      const [g1, g2] = [s1, s2].map((st) => st.guilds.get(guild) ?? blankGuild());
      if (g1.stems + g1.seedlings + g1.ingrowth + g2.ingrowth + g2.stems + g2.seedlings === 0) {
        continue;
      }
      guildRows.push([
        state, id, guild, g1.stems.toFixed(2), g1.saplings.toFixed(2), g1.agb.toFixed(4),
        g1.bg.toFixed(4), g1.foliage.toFixed(4), g1.basal.toFixed(4), g1.seedlings.toFixed(2),
        g1.ingrowth.toFixed(2), g2.ingrowth.toFixed(2), g2.ingrowthC.toFixed(4),
        g2.stems.toFixed(2), g2.seedlings.toFixed(2),
      ].join(','));
    }
  }

  // One weather point per state, at the mean of the selected plots. The first three states
  // reuse the files of the tree-growth archive.
  const weatherName = `nasa-power-${state.toLowerCase()}.csv`;
  const reused = path.join(root, 'data', 'sites', 'fia-trees', weatherName);
  if (fs.existsSync(reused)) {
    counts.weather = { file: `../fia-trees/${weatherName}` };
  } else {
    const latitude = (latitudeSum / placed).toFixed(2);
    const longitude = (longitudeSum / placed).toFixed(2);
    const file = path.join(outDir, weatherName);
    if (!fs.existsSync(file)) {
      const weatherUrl = 'https://power.larc.nasa.gov/api/temporal/daily/point?parameters='
        + 'T2M_MIN,T2M_MAX,PRECTOTCORR,RH2M,ALLSKY_SFC_SW_DWN,WS2M'
        + `&community=AG&longitude=${longitude}&latitude=${latitude}`
        + `&start=20000101&end=${WEATHER_END_YEAR}1231&format=CSV`;
      const weather = await (await fetch(weatherUrl)).text();
      if (!weather.includes('YEAR,DOY')) throw new Error(`${state}: weather request failed`);
      fs.writeFileSync(file, weather);
    }
    counts.weather = { latitude, longitude, sha256: sha256(fs.readFileSync(file, 'utf8')) };
  }
  summary[state] = counts;
}

const plotsCsv = [
  'site,region_role,plot_id,split,lat_fuzzed,lon_fuzzed,elev_m,year_0,year_1,year_2,'
  + 'stand_age_1,forest_type,agb_c_1_mg_ha,agb_c_2_mg_ha,stems_1_ha,stems_2_ha,ba_1_m2_ha,'
  + 'saplings_1_ha,'
  + 'seedlings_1_ha,seedlings_2_ha,ingrowth_previous_ha,ingrowth_ha,ingrowth_c_mg_ha',
  ...plotRows,
].join('\n') + '\n';
const guildsCsv = [
  'site,plot_id,guild,stems_1_ha,saplings_1_ha,agb_c_1_mg_ha,bg_c_1_mg_ha,foliage_c_1_mg_ha,'
  + 'ba_1_m2_ha,seedlings_1_ha,ingrowth_previous_ha,ingrowth_ha,ingrowth_c_mg_ha,stems_2_ha,'
  + 'seedlings_2_ha',
  ...guildRows,
].join('\n') + '\n';
fs.writeFileSync(path.join(outDir, 'plots.csv'), plotsCsv);
fs.writeFileSync(path.join(outDir, 'guilds.csv'), guildsCsv);
console.log(JSON.stringify({
  outDir,
  summary,
  sha256: { plots: sha256(plotsCsv), guilds: sha256(guildsCsv) },
}, null, 2));

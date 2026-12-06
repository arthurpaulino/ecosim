#!/usr/bin/env node
// Curate plot-level biomass of remeasured, undisturbed forest-inventory plots in three
// regions from the USFS FIA DataMart, for the second succession test of the cohort clock.
//
// Source: https://apps.fs.usda.gov/fia/datamart/CSV/ (STATE_PLOT, STATE_COND, STATE_TREE,
// REF_SPECIES). Public plot coordinates are perturbed by the Forest Service.
//
// A plot enters under the rules of `fetch-fia-trees.mjs`: three consecutive visits of the
// national design three to ten years apart, the last no later than 2025, and at the last
// two visits one forested condition of natural origin over the whole plot with no recorded
// disturbance or treatment. A plot with a cut stem at the last visit is dropped. Every
// eligible plot is kept. Weather is that of `data/sites/fia-trees/`.
//
// Usage: node scripts/data/fetch-fia-stands.mjs [CACHE_DIR]
//   CACHE_DIR holds the raw state tables between runs (default: a directory under the
//   system temporary directory). Missing tables are downloaded; the three tree tables
//   total about 850 MB.
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import { pipeline } from 'node:stream/promises';
import { Readable } from 'node:stream';

const root = path.join(path.dirname(new URL(import.meta.url).pathname), '..');
const outDir = path.join(root, 'data', 'sites', 'fia-stands');
const cache = process.argv[2] ?? path.join(os.tmpdir(), 'fia-datamart-cache');
fs.mkdirSync(outDir, { recursive: true });
fs.mkdirSync(cache, { recursive: true });

const BASE = 'https://apps.fs.usda.gov/fia/datamart/CSV';
const STATES = ['VT', 'WV', 'SC'];
const INCH_TO_CM = 2.54;
const FT_TO_M = 0.3048;
const LB_TO_KG = 0.45359237;
const PER_ACRE_TO_PER_HA = 2.4710538147;
const MIN_DIA_IN = 1.0;
const WEATHER_END_YEAR = 2025;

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

const treePlots = new Set(
  fs.readFileSync(path.join(root, 'data', 'sites', 'fia-trees', 'plots.csv'), 'utf8')
    .trim().split('\n').slice(1).map((line) => line.split(',').slice(0, 2).join(':')),
);

const plotRows = [];
const cohortRows = [];
const summary = {};

for (const state of STATES) {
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
    for (const role of ['first', 'middle', 'last']) wanted.set(chain[role].cn, { id, role });
  }

  // Live and dead stems at the three visits of every chain.
  const stats = new Map();
  const live = new Map();
  const closing = [];
  const blank = () => ({
    agb: 0, bg: 0, foliage: 0, stems: 0, basal: 0, cut: 0, guilds: new Map(),
  });
  await scan(
    `${state}_TREE`,
    ['CN', 'PLT_CN', 'PREV_TRE_CN', 'STATUSCD', 'SPCD', 'DIA', 'TPA_UNADJ', 'CARBON_AG',
      'CARBON_BG', 'DRYBIO_FOLIAGE'],
    (get) => {
      const visit = wanted.get(get('PLT_CN'));
      if (!visit) return;
      const key = `${visit.id}:${visit.role}`;
      const st = stats.get(key) ?? blank();
      stats.set(key, st);
      const status = get('STATUSCD');
      const perHa = Number(get('TPA_UNADJ')) * PER_ACRE_TO_PER_HA;
      if (status === '3' && visit.role === 'last') st.cut += 1;
      if (!(perHa > 0)) return;
      const spcd = Math.round(Number(get('SPCD')));
      const meta = speciesRef.get(spcd);
      const diaIn = Number(get('DIA'));
      const agb = (Number(get('CARBON_AG')) || 0) * LB_TO_KG * perHa / 1000;
      const record = { id: visit.id, role: visit.role, previous: get('PREV_TRE_CN'), status, agb, perHa };
      if (status === '1' && diaIn >= MIN_DIA_IN && agb > 0) {
        const bg = (Number(get('CARBON_BG')) || 0) * LB_TO_KG * perHa / 1000;
        const foliage = (Number(get('DRYBIO_FOLIAGE')) || 0) * (meta?.carbonRatio ?? 0.47)
          * LB_TO_KG * perHa / 1000;
        st.agb += agb;
        st.bg += bg;
        st.foliage += foliage;
        st.stems += perHa;
        st.basal += Math.PI * (diaIn * INCH_TO_CM / 200) ** 2 * perHa;
        const guild = classifyGuild(spcd, meta);
        const g = st.guilds.get(guild) ?? { stems: 0, agb: 0, bg: 0, foliage: 0, dia: 0 };
        st.guilds.set(guild, g);
        g.stems += perHa;
        g.agb += agb;
        g.bg += bg;
        g.foliage += foliage;
        g.dia += diaIn * INCH_TO_CM * perHa;
        if (visit.role === 'middle') live.set(get('CN'), record);
        if (visit.role === 'last') closing.push(record);
      } else if (visit.role === 'last') {
        closing.push({ ...record, status: status === '1' ? 'small' : status });
      }
    },
  );

  // Between the last two visits: growth of stems alive at both, biomass of stems that
  // died, and biomass of stems that entered.
  const change = new Map();
  const seen = new Set();
  for (const r of closing) {
    const c = change.get(r.id) ?? { survivor: 0, ingrowth: 0, ingrowthStems: 0, died: 0, diedStems: 0 };
    change.set(r.id, c);
    const before = live.get(r.previous);
    if (before) seen.add(r.previous);
    if (r.status === '1' && before) c.survivor += r.agb - before.agb;
    else if (r.status === '1') {
      c.ingrowth += r.agb;
      c.ingrowthStems += r.perHa;
    } else if (before) {
      c.died += before.agb;
      c.diedStems += before.perHa;
    }
  }
  // A stem alive at the middle visit with no record at the last one counts as lost.
  for (const [cn, r] of live) {
    if (seen.has(cn)) continue;
    const c = change.get(r.id);
    if (!c) continue;
    c.died += r.agb;
    c.diedStems += r.perHa;
  }

  const counts = { development: 0, held_out: 0, also_in_fia_trees: 0 };
  for (const [id, chain] of [...chains].sort((a, b) => (a[0] < b[0] ? -1 : 1))) {
    const [s0, s1, s2] = ['first', 'middle', 'last'].map((role) => stats.get(`${id}:${role}`));
    if (!s0 || !s1 || !s2 || !(s1.agb > 0) || !(s0.agb > 0) || s2.cut > 0) continue;
    const split = fnv1a(id) % 2 === 0 ? 'development' : 'held_out';
    const inTrees = treePlots.has(`${state}:${id}`);
    counts[split] += 1;
    counts.also_in_fia_trees += inTrees ? 1 : 0;
    const cond = eligible(chain.middle.cn);
    const c = change.get(id) ?? { survivor: 0, ingrowth: 0, ingrowthStems: 0, died: 0, diedStems: 0 };
    plotRows.push([
      state, id, split, inTrees ? 1 : 0,
      chain.middle.latitude.toFixed(4), chain.middle.longitude.toFixed(4),
      ((chain.middle.elevationFt ?? 0) * FT_TO_M).toFixed(0),
      chain.first.at.toFixed(3), chain.middle.at.toFixed(3), chain.last.at.toFixed(3),
      cond.standAge ?? '', cond.forestType, cond.siteClass,
      s0.agb.toFixed(4), s1.agb.toFixed(4), s2.agb.toFixed(4), s1.bg.toFixed(4),
      s1.foliage.toFixed(4), s0.stems.toFixed(2), s1.stems.toFixed(2), s2.stems.toFixed(2),
      s1.basal.toFixed(4), s2.basal.toFixed(4), c.survivor.toFixed(4), c.died.toFixed(4),
      c.ingrowth.toFixed(4), c.diedStems.toFixed(2), c.ingrowthStems.toFixed(2),
    ].join(','));
    for (const [visit, st] of [[1, s1], [2, s2]]) {
      for (const guild of [...st.guilds.keys()].sort()) {
        const g = st.guilds.get(guild);
        cohortRows.push([
          state, id, visit, guild, g.stems.toFixed(2), g.agb.toFixed(4), g.bg.toFixed(4),
          g.foliage.toFixed(4), (g.dia / g.stems).toFixed(2),
        ].join(','));
      }
    }
  }
  summary[state] = counts;
}

const plotsCsv = [
  'site,plot_id,split,in_fia_trees,lat_fuzzed,lon_fuzzed,elev_m,year_0,year_1,year_2,'
  + 'stand_age_1,forest_type,site_class,agb_c_0_mg_ha,agb_c_1_mg_ha,agb_c_2_mg_ha,'
  + 'bg_c_1_mg_ha,foliage_c_1_mg_ha,stems_0_ha,stems_1_ha,stems_2_ha,ba_1_m2_ha,ba_2_m2_ha,'
  + 'survivor_growth_c_mg_ha,died_c_mg_ha,ingrowth_c_mg_ha,died_stems_ha,ingrowth_stems_ha',
  ...plotRows,
].join('\n') + '\n';
const cohortsCsv = [
  'site,plot_id,visit,guild,stems_ha,agb_c_mg_ha,bg_c_mg_ha,foliage_c_mg_ha,mean_dbh_cm',
  ...cohortRows,
].join('\n') + '\n';
fs.writeFileSync(path.join(outDir, 'plots.csv'), plotsCsv);
fs.writeFileSync(path.join(outDir, 'cohorts.csv'), cohortsCsv);
console.log(JSON.stringify({
  outDir,
  summary,
  sha256: { plots: sha256(plotsCsv), cohorts: sha256(cohortsCsv) },
}, null, 2));

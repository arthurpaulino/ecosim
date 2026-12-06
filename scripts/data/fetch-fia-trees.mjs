#!/usr/bin/env node
// Retrieve and curate remeasured individual trees from the USFS FIA DataMart for roadmap
// item A4 (growth and mortality on tagged trees), and NASA POWER daily weather per state.
//
// Source: https://apps.fs.usda.gov/fia/datamart/CSV/ (STATE_PLOT, STATE_COND, STATE_TREE).
// Public plot coordinates are perturbed by the Forest Service; they are used only to place
// one weather point per state.
//
// A plot enters when it has three consecutive visits of the national design, one forested
// condition covering the whole plot at the last two, natural stand origin, and no recorded
// disturbance or treatment at the last two visits. Trees are the live stems of 12.7 cm
// (5.0 in) diameter or more on the four subplots at the middle visit.
//
// Usage: node scripts/data/fetch-fia-trees.mjs [CACHE_DIR]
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
const outDir = path.join(root, 'data', 'sites', 'fia-trees');
const cache = process.argv[2] ?? path.join(os.tmpdir(), 'fia-datamart-cache');
fs.mkdirSync(outDir, { recursive: true });
fs.mkdirSync(cache, { recursive: true });

const BASE = 'https://apps.fs.usda.gov/fia/datamart/CSV';
// Three forest regions: northern hardwoods, central Appalachian hardwoods, southern pine
// and hardwood.
const STATES = ['VT', 'WV', 'SC'];
const PLOTS_PER_SPLIT = 100;
const INCH_TO_CM = 2.54;
const FT_TO_M = 0.3048;
const LB_TO_KG = 0.45359237;
const MIN_DIA_IN = 5.0;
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

const plotRows = [];
const treeRows = [];
const summary = {};

for (const state of STATES) {
  // 1. Visits of the national design that sampled forest.
  const visits = new Map();
  await scan(
    `${state}_PLOT`,
    ['CN', 'PREV_PLT_CN', 'INVYR', 'STATECD', 'UNITCD', 'COUNTYCD', 'PLOT', 'PLOT_STATUS_CD',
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
        month,
        day,
        at: decimalYear(year, month, day),
        latitude: number(get('LAT')),
        longitude: number(get('LON')),
        elevationFt: number(get('ELEV')),
      });
    },
  );

  // 2. Conditions: one forested condition over the whole plot, natural origin, no recorded
  //    disturbance or treatment.
  const conditions = new Map();
  await scan(
    `${state}_COND`,
    ['PLT_CN', 'CONDID', 'COND_STATUS_CD', 'CONDPROP_UNADJ', 'STDORGCD', 'STDAGE', 'FORTYPCD',
      'SITECLCD', 'PHYSCLCD', 'SLOPE', 'ASPECT', 'DSTRBCD1', 'DSTRBCD2', 'DSTRBCD3', 'TRTCD1',
      'TRTCD2', 'TRTCD3'],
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
        physiography: get('PHYSCLCD'),
        slopePct: number(get('SLOPE')),
        aspectDeg: number(get('ASPECT')),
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

  // 3. The latest chain of three visits per plot.
  const chains = new Map();
  for (const last of visits.values()) {
    const middle = visits.get(last.previous);
    const first = middle && visits.get(middle.previous);
    // The last visit must fall inside the weather record.
    if (!first || last.year > WEATHER_END_YEAR || !eligible(last.cn) || !eligible(middle.cn)) {
      continue;
    }
    const interval = last.at - middle.at;
    const before = middle.at - first.at;
    if (interval < 3 || interval > 10 || before < 3 || before > 10) continue;
    const held = chains.get(last.id);
    if (!held || held.last.at < last.at) chains.set(last.id, { first, middle, last });
  }

  // 4. Location-disjoint split, then the same number of plots on each side.
  const chosen = [];
  for (const split of ['development', 'held_out']) {
    const side = [...chains.entries()]
      .map(([id, chain]) => ({ id, chain, hash: fnv1a(id) }))
      .filter((p) => (p.hash % 2 === 0) === (split === 'development'))
      .sort((a, b) => a.hash - b.hash || (a.id < b.id ? -1 : 1))
      .slice(0, PLOTS_PER_SPLIT);
    for (const p of side) chosen.push({ ...p, split });
  }
  const wanted = new Map();
  for (const p of chosen) {
    for (const role of ['first', 'middle', 'last']) wanted.set(p.chain[role].cn, { plot: p, role });
  }

  // 5. Tree records at the three visits.
  const records = new Map();
  await scan(
    `${state}_TREE`,
    ['CN', 'PLT_CN', 'PREV_TRE_CN', 'SUBP', 'TREE', 'STATUSCD', 'SPCD', 'SPGRPCD', 'DIA',
      'DIAHTCD', 'HT', 'CR', 'CCLCD', 'AGENTCD', 'DIACHECK', 'TPA_UNADJ', 'CARBON_AG',
      'CARBON_BG', 'DRYBIO_FOLIAGE'],
    (get) => {
      const visit = wanted.get(get('PLT_CN'));
      if (!visit) return;
      records.set(get('CN'), {
        cn: get('CN'),
        plot: visit.plot,
        role: visit.role,
        previous: get('PREV_TRE_CN'),
        subplot: get('SUBP'),
        tree: get('TREE'),
        status: get('STATUSCD'),
        species: String(Number(get('SPCD'))),
        group: String(Number(get('SPGRPCD'))),
        diaIn: number(get('DIA')),
        atBreastHeight: get('DIAHTCD') === '' || get('DIAHTCD') === '1',
        heightFt: number(get('HT')),
        crownRatio: number(get('CR')),
        crownClass: get('CCLCD') === '' ? '' : String(Number(get('CCLCD'))),
        agent: get('AGENTCD') === '' ? '' : String(Number(get('AGENTCD'))),
        checked: zero(get('DIACHECK')),
        carbonAgLb: number(get('CARBON_AG')),
        carbonBgLb: number(get('CARBON_BG')),
        foliageLb: number(get('DRYBIO_FOLIAGE')),
      });
    },
  );
  const successor = new Map();
  for (const r of records.values()) {
    if (r.role === 'last' && r.previous) successor.set(r.previous, r);
  }

  const counts = { plots: { development: 0, held_out: 0 }, trees: 0, scored: 0, died: 0 };
  const perPlot = new Map();
  for (const r of records.values()) {
    if (r.role !== 'middle' || r.status !== '1' || !(r.diaIn >= MIN_DIA_IN)) continue;
    if (!['1', '2', '3', '4'].includes(r.subplot)) continue;
    if (!(r.heightFt > 0) || !(r.carbonAgLb > 0) || !(r.carbonBgLb > 0)) continue;
    const next = successor.get(r.cn);
    const before = records.get(r.previous);
    let fate = 'missing';
    if (next?.status === '1') fate = 'alive';
    else if (next?.status === '2') fate = 'dead';
    else if (next?.status === '3') fate = 'cut';
    const measured = (x) => x && x.status === '1' && x.diaIn > 0 && x.atBreastHeight && x.checked;
    const row = {
      subplot: r.subplot,
      tree: r.tree,
      species: r.species,
      group: r.group,
      softwood: Number(r.species) < 300 ? 1 : 0,
      dia0: measured(before) && before.role === 'first' ? before.diaIn * INCH_TO_CM : null,
      dia1: r.diaIn * INCH_TO_CM,
      dia1Clean: r.atBreastHeight && r.checked,
      dia2: fate === 'alive' && measured(next) ? next.diaIn * INCH_TO_CM : null,
      fate,
      height: r.heightFt * FT_TO_M,
      crownRatio: r.crownRatio,
      crownClass: r.crownClass,
      carbonAg: r.carbonAgLb * LB_TO_KG,
      carbonBg: r.carbonBgLb * LB_TO_KG,
      foliage: (r.foliageLb ?? 0) * LB_TO_KG,
      agent: fate === 'dead' ? next.agent : '',
    };
    const list = perPlot.get(r.plot.id) ?? [];
    list.push(row);
    perPlot.set(r.plot.id, list);
  }

  let latitudeSum = 0;
  let longitudeSum = 0;
  let placed = 0;
  for (const p of chosen.sort((a, b) => (a.id < b.id ? -1 : 1))) {
    const trees = perPlot.get(p.id);
    // A plot whose trees include a cut stem was treated without the code saying so.
    if (!trees || trees.some((t) => t.fate === 'cut')) continue;
    const { first, middle, last } = p.chain;
    const cond = eligible(middle.cn);
    counts.plots[p.split] += 1;
    latitudeSum += middle.latitude;
    longitudeSum += middle.longitude;
    placed += 1;
    const date = (v) => `${v.year}-${String(v.month).padStart(2, '0')}-${String(v.day).padStart(2, '0')}`;
    plotRows.push([
      state, p.id, p.split, middle.latitude.toFixed(4), middle.longitude.toFixed(4),
      ((middle.elevationFt ?? 0) * FT_TO_M).toFixed(0), date(first), date(middle), date(last),
      cond.standAge ?? '', cond.forestType, cond.siteClass, cond.physiography,
      cond.slopePct ?? '', cond.aspectDeg ?? '',
    ].join(','));
    trees.sort((a, b) => Number(a.subplot) - Number(b.subplot) || Number(a.tree) - Number(b.tree));
    for (const t of trees) {
      counts.trees += 1;
      if (t.dia0 !== null && t.dia2 !== null && t.dia1Clean) counts.scored += 1;
      if (t.fate === 'dead') counts.died += 1;
      const fixed = (v, digits) => (v === null || v === undefined ? '' : v.toFixed(digits));
      treeRows.push([
        state, p.id, t.subplot, t.tree, t.species, t.group, t.softwood,
        fixed(t.dia0, 2), fixed(t.dia1, 2), t.dia1Clean ? 1 : 0, fixed(t.dia2, 2), t.fate,
        t.height.toFixed(2), t.crownRatio ?? '', t.crownClass, t.carbonAg.toFixed(2),
        t.carbonBg.toFixed(2), t.foliage.toFixed(2), t.agent,
      ].join(','));
    }
  }

  // 6. One weather point per state, at the mean of the selected plots.
  const latitude = (latitudeSum / placed).toFixed(2);
  const longitude = (longitudeSum / placed).toFixed(2);
  const weatherUrl = 'https://power.larc.nasa.gov/api/temporal/daily/point?parameters='
    + 'T2M_MIN,T2M_MAX,PRECTOTCORR,RH2M,ALLSKY_SFC_SW_DWN,WS2M'
    + `&community=AG&longitude=${longitude}&latitude=${latitude}`
    + `&start=20000101&end=${WEATHER_END_YEAR}1231&format=CSV`;
  const weather = await (await fetch(weatherUrl)).text();
  if (!weather.includes('YEAR,DOY')) throw new Error(`${state}: weather request failed`);
  fs.writeFileSync(path.join(outDir, `nasa-power-${state.toLowerCase()}.csv`), weather);
  summary[state] = { ...counts, weather: { latitude, longitude, sha256: sha256(weather) } };
}

const plotsCsv = [
  'site,plot_id,split,lat_fuzzed,lon_fuzzed,elev_m,date_0,date_1,date_2,stand_age_1,'
  + 'forest_type,site_class,physiography,slope_pct,aspect_deg',
  ...plotRows,
].join('\n') + '\n';
const treesCsv = [
  'site,plot_id,subplot,tree,spcd,spgrpcd,softwood,dia_0_cm,dia_1_cm,dia_1_clean,dia_2_cm,'
  + 'fate,height_1_m,crown_ratio_1_pct,crown_class_1,carbon_ag_1_kg,carbon_bg_1_kg,'
  + 'foliage_1_kg,agent_2',
  ...treeRows,
].join('\n') + '\n';
fs.writeFileSync(path.join(outDir, 'plots.csv'), plotsCsv);
fs.writeFileSync(path.join(outDir, 'trees.csv'), treesCsv);
console.log(JSON.stringify({
  outDir,
  summary,
  sha256: { plots: sha256(plotsCsv), trees: sha256(treesCsv) },
}, null, 2));

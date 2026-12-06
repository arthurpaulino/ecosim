#!/usr/bin/env node
// Curate strictly single-agent fire, windthrow, and harvest remeasurement pairs from
// USFS FIA DataMart for Vermont (VT), West Virginia (WV), and South Carolina (SC)
// for Horizon 2 B9 (disturbance processes on cohort-landscape-clock).
//
// Source: https://apps.fs.usda.gov/fia/datamart/CSV/ (STATE_PLOT, STATE_COND, STATE_TREE,
// REF_SPECIES). Public plot coordinates are perturbed by the Forest Service.
// Weather is reused from data/sites/fia-trees/nasa-power-{vt,wv,sc}.csv.
//
// Usage: node scripts/data/fetch-fia-stand-disturbances.mjs [CACHE_DIR]
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import { pipeline } from 'node:stream/promises';
import { Readable } from 'node:stream';

const root = path.join(path.dirname(new URL(import.meta.url).pathname), '..');
const outDir = path.join(root, 'data', 'sites', 'fia-stands-disturbances');
const cache = process.argv[2] ?? path.join(os.tmpdir(), 'fia-datamart-cache');
fs.mkdirSync(outDir, { recursive: true });
fs.mkdirSync(cache, { recursive: true });

const BASE = 'https://apps.fs.usda.gov/fia/datamart/CSV';
const STATES = ['VT', 'WV', 'SC'];
const LB_TO_KG = 0.45359237;
const PER_ACRE_TO_PER_HA = 2.4710538147;
const MIN_DIA_IN = 1.0;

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

const num = (s) => (s === '' ? 0 : Number(s));

function classifyGuild(spcd, meta) {
  const genus = (meta?.genus || '').toLowerCase();
  if (meta?.softwood) {
    if (genus === 'pinus' && spcd !== 129) return 'pitch_yellow_pine';
    return 'other_conifer';
  }
  if (genus === 'quercus' || genus === 'carya') return 'oak_hickory';
  if (spcd === 316 || genus === 'liquidambar' || genus === 'nyssa') return 'red_maple_sweetgum';
  if (['liriodendron', 'betula', 'populus', 'prunus', 'sassafras', 'robinia', 'ailanthus'].includes(genus)) {
    return 'birch_tulip_pioneer';
  }
  return 'beech_sugar_maple_tolerant';
}

const speciesRef = new Map();
await scan('REF_SPECIES', ['SPCD', 'GENUS', 'SFTWD_HRDWD', 'CARBON_RATIO_LIVE'], (get) => {
  speciesRef.set(Math.round(Number(get('SPCD'))), {
    genus: get('GENUS'),
    softwood: get('SFTWD_HRDWD') === 'S',
    carbonRatio: Number(get('CARBON_RATIO_LIVE')) || 0.47,
  });
});

const eventRows = [];
const cohortRows = [];

for (const state of STATES) {
  console.error(`Scanning ${state}...`);
  const plots = new Map();
  await scan(
    `${state}_PLOT`,
    ['CN', 'PREV_PLT_CN', 'STATECD', 'UNITCD', 'COUNTYCD', 'PLOT', 'PLOT_STATUS_CD', 'INVYR', 'REMPER', 'LAT', 'LON', 'ELEV'],
    (get) => {
      const cn = get('CN');
      if (!cn) return;
      plots.set(cn, {
        cn,
        prevCn: get('PREV_PLT_CN'),
        loc: `${state}-${get('STATECD')}-${get('UNITCD')}-${get('COUNTYCD')}-${get('PLOT')}`,
        status: num(get('PLOT_STATUS_CD')),
        invyr: Math.round(num(get('INVYR'))),
        remper: Number(get('REMPER')) || 0,
        lat: Number(get('LAT')) || 0,
        lon: Number(get('LON')) || 0,
        elevM: (Number(get('ELEV')) || 0) * 0.3048,
      });
    },
  );

  const conds = new Map();
  await scan(
    `${state}_COND`,
    [
      'PLT_CN', 'CONDID', 'COND_STATUS_CD', 'CONDPROP_UNADJ', 'STDAGE', 'STDORGCD',
      'DSTRBCD1', 'DSTRBCD2', 'DSTRBCD3', 'TRTCD1', 'TRTCD2', 'TRTCD3',
    ],
    (get) => {
      const plt = get('PLT_CN');
      if (!plt || Math.round(num(get('CONDID'))) !== 1) return;
      conds.set(plt, {
        status: Math.round(num(get('COND_STATUS_CD'))),
        prop: Number(get('CONDPROP_UNADJ')) || 0,
        age: Math.round(num(get('STDAGE'))),
        origin: Math.round(num(get('STDORGCD'))),
        d1: Math.round(num(get('DSTRBCD1'))),
        d2: Math.round(num(get('DSTRBCD2'))),
        d3: Math.round(num(get('DSTRBCD3'))),
        t1: Math.round(num(get('TRTCD1'))),
        t2: Math.round(num(get('TRTCD2'))),
        t3: Math.round(num(get('TRTCD3'))),
      });
    },
  );

  // Choose latest eligible single-agent disturbed remeasurement per physical plot location.
  const chosenByLoc = new Map();
  for (const p2 of plots.values()) {
    if (p2.status !== 1 || p2.invyr < 2005 || p2.invyr > 2025) continue;
    if (p2.remper < 3.0 || p2.remper > 10.0) continue;
    const p1 = plots.get(p2.prevCn);
    if (!p1 || p1.status !== 1 || p1.invyr < 2000) continue;
    const c1 = conds.get(p1.cn);
    const c2 = conds.get(p2.cn);
    if (!c1 || !c2) continue;
    if (c1.status !== 1 || c2.status !== 1 || c1.prop < 0.99 || c2.prop < 0.99) continue;
    if (c1.origin !== 0 || c1.age <= 0) continue;

    // Strictly single-agent disturbance with zero secondary disturbances/treatments.
    let regime = null;
    if ([30, 31, 32].includes(c2.d1) && c2.d2 === 0 && c2.d3 === 0 && c2.t1 === 0 && c2.t2 === 0 && c2.t3 === 0) {
      regime = 'fire';
    } else if (c2.d1 === 52 && c2.d2 === 0 && c2.d3 === 0 && c2.t1 === 0 && c2.t2 === 0 && c2.t3 === 0) {
      regime = 'wind';
    } else if (c2.t1 === 10 && c2.t2 === 0 && c2.t3 === 0 && c2.d1 === 0 && c2.d2 === 0 && c2.d3 === 0) {
      regime = 'harvest';
    } else {
      continue;
    }

    const existing = chosenByLoc.get(p2.loc);
    if (!existing || p2.invyr > existing.p2.invyr) {
      chosenByLoc.set(p2.loc, { state, p1, p2, c1, c2, regime });
    }
  }

  const wantedCns = new Set();
  for (const entry of chosenByLoc.values()) {
    wantedCns.add(entry.p1.cn);
    wantedCns.add(entry.p2.cn);
  }
  console.error(`  ${state}: ${chosenByLoc.size} candidate single-agent disturbed locations`);

  // Accumulate live guild cohorts (STATUSCD == 1) and removed/cut totals (STATUSCD == 3) per PLT_CN.
  const liveByPlt = new Map();
  const cutByPlt = new Map();
  await scan(
    `${state}_TREE`,
    ['PLT_CN', 'CONDID', 'STATUSCD', 'SPCD', 'DIA', 'TPA_UNADJ', 'CARBON_AG', 'CARBON_BG', 'DRYBIO_AG', 'DRYBIO_FOLIAGE'],
    (get) => {
      const plt = get('PLT_CN');
      if (!wantedCns.has(plt)) return;
      if (Math.round(num(get('CONDID'))) !== 1) return;
      const status = Math.round(num(get('STATUSCD')));
      if (status !== 1 && status !== 3) return;
      const dia = Number(get('DIA')) || 0;
      const tpa = Number(get('TPA_UNADJ')) || 0;
      if (dia < MIN_DIA_IN || tpa <= 0) return;

      const spcd = Math.round(num(get('SPCD')));
      const meta = speciesRef.get(spcd);
      const ratio = meta?.carbonRatio || 0.47;
      const stemsHa = tpa * PER_ACRE_TO_PER_HA;
      const cAgLb = Number(get('CARBON_AG')) || (Number(get('DRYBIO_AG')) || 0) * ratio;
      const cBgLb = Number(get('CARBON_BG')) || cAgLb * 0.22;
      const cFolLb = (Number(get('DRYBIO_FOLIAGE')) || 0) * ratio;
      const agbMg = (cAgLb * LB_TO_KG * stemsHa) / 1000.0;
      const bgMg = (cBgLb * LB_TO_KG * stemsHa) / 1000.0;
      const folMg = Math.min((cFolLb * LB_TO_KG * stemsHa) / 1000.0, agbMg * 0.4);

      if (status === 3) {
        let cut = cutByPlt.get(plt);
        if (!cut) {
          cut = { stemsHa: 0, agbMg: 0 };
          cutByPlt.set(plt, cut);
        }
        cut.stemsHa += stemsHa;
        cut.agbMg += agbMg;
        return;
      }

      const guild = classifyGuild(spcd, meta);
      let gmap = liveByPlt.get(plt);
      if (!gmap) {
        gmap = new Map();
        liveByPlt.set(plt, gmap);
      }
      let acc = gmap.get(guild);
      if (!acc) {
        acc = { stemsHa: 0, agbMg: 0, bgMg: 0, folMg: 0 };
        gmap.set(guild, acc);
      }
      acc.stemsHa += stemsHa;
      acc.agbMg += agbMg;
      acc.bgMg += bgMg;
      acc.folMg += folMg;
    },
  );

  for (const entry of chosenByLoc.values()) {
    const g1 = liveByPlt.get(entry.p1.cn);
    const g2 = liveByPlt.get(entry.p2.cn);
    if (!g1 || g1.size === 0) continue;

    let agb1 = 0, stems1 = 0, agb2 = 0, stems2 = 0;
    for (const v of g1.values()) { agb1 += v.agbMg; stems1 += v.stemsHa; }
    if (g2) {
      for (const v of g2.values()) { agb2 += v.agbMg; stems2 += v.stemsHa; }
    }
    if (agb1 < 5.0 || stems1 < 10.0) continue;
    // Drop fire/wind plots that also had unrecorded logging (cut stems at visit 2).
    const cut2 = cutByPlt.get(entry.p2.cn) || { stemsHa: 0, agbMg: 0 };
    if ((entry.regime === 'fire' || entry.regime === 'wind') && cut2.stemsHa > 0) continue;

    const split = fnv1a(entry.p2.loc) % 2 === 0 ? 'development' : 'held_out';
    eventRows.push({
      id: entry.p2.loc,
      state: entry.state,
      split,
      regime: entry.regime,
      dstrbcd1: entry.c2.d1,
      trtcd1: entry.c2.t1,
      invyr1: entry.p1.invyr,
      invyr2: entry.p2.invyr,
      remper: entry.p2.remper,
      age1: entry.c1.age,
      agb1,
      agb2,
      stems1,
      stems2,
      cutStemsHa: cut2.stemsHa,
      cutAgbMg: cut2.agbMg,
      lat: entry.p2.lat,
      lon: entry.p2.lon,
      elevM: entry.p2.elevM,
    });
    for (const [guild, v] of [...g1.entries()].sort()) {
      cohortRows.push({ id: entry.p2.loc, visit: 1, guild, ...v });
    }
    if (g2) {
      for (const [guild, v] of [...g2.entries()].sort()) {
        cohortRows.push({ id: entry.p2.loc, visit: 2, guild, ...v });
      }
    }
  }
}

eventRows.sort((a, b) => a.id.localeCompare(b.id));
cohortRows.sort((a, b) => a.id.localeCompare(b.id) || a.visit - b.visit || a.guild.localeCompare(b.guild));

const eventsCsv = [
  'event_id,state,split,regime,dstrbcd1,trtcd1,invyr_1,invyr_2,remper_yr,stand_age_1,agb_c_1_mg_ha,agb_c_2_mg_ha,stems_1_ha,stems_2_ha,cut_stems_ha,cut_agb_c_mg_ha,lat_fuzzed,lon_fuzzed,elev_m',
  ...eventRows.map((r) => [
    r.id, r.state, r.split, r.regime, r.dstrbcd1, r.trtcd1, r.invyr1, r.invyr2,
    r.remper.toFixed(2), r.age1, r.agb1.toFixed(4), r.agb2.toFixed(4),
    r.stems1.toFixed(2), r.stems2.toFixed(2), r.cutStemsHa.toFixed(2), r.cutAgbMg.toFixed(4),
    r.lat.toFixed(5), r.lon.toFixed(5), r.elevM.toFixed(1),
  ].join(',')),
].join('\n') + '\n';

const cohortsCsv = [
  'event_id,visit,guild,stems_ha,agb_c_mg_ha,bg_c_mg_ha,foliage_c_mg_ha',
  ...cohortRows.map((r) => [
    r.id, r.visit, r.guild, r.stemsHa.toFixed(2), r.agbMg.toFixed(4), r.bgMg.toFixed(4), r.folMg.toFixed(4),
  ].join(',')),
].join('\n') + '\n';

fs.writeFileSync(path.join(outDir, 'events.csv'), eventsCsv);
fs.writeFileSync(path.join(outDir, 'cohorts.csv'), cohortsCsv);

const counts = {};
for (const r of eventRows) {
  counts[r.regime] = counts[r.regime] || { development: 0, held_out: 0, byState: {} };
  counts[r.regime][r.split]++;
  counts[r.regime].byState[r.state] = (counts[r.regime].byState[r.state] || 0) + 1;
}
console.log(JSON.stringify({
  total_events: eventRows.length,
  events_sha256: sha256(eventsCsv),
  cohorts_sha256: sha256(cohortsCsv),
  counts,
}, null, 2));

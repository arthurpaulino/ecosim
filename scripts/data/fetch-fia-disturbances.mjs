#!/usr/bin/env node
// Retrieve and curate USFS FIA fire, windthrow, and timber-harvest remeasurement records
// across five Northeastern US states (NJ, NH, MA, CT, MD) for Horizon 2 B4–B6 validation.
//
// Source: USDA Forest Service Forest Inventory and Analysis (FIA) DataMart
//   https://apps.fs.usda.gov/fia/datamart/CSV/
// Terms of use: not confirmed (see PROVENANCE.md); U.S. government works are in general not subject to copyright (17 U.S.C. § 105).
// Public plot coordinates are fuzzed and swapped per 7 U.S.C. § 2276.
//
// Usage: node scripts/data/fetch-fia-disturbances.mjs
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

const root = path.join(path.dirname(new URL(import.meta.url).pathname), '..');
const outDir = path.join(root, 'data', 'sites', 'fia-disturbances');
fs.mkdirSync(outDir, { recursive: true });

const STATES = ['NJ', 'NH', 'MA', 'CT', 'MD'];
const BASE = 'https://apps.fs.usda.gov/fia/datamart/CSV';
const LB_TO_KG = 0.45359237;
const PER_ACRE_TO_PER_HA = 1 / 0.40468564224;
const INCH_TO_CM = 2.54;

function sha256(str) {
  return crypto.createHash('sha256').update(str).digest('hex');
}

function fnv1a(str) {
  let h = 2166136261 >>> 0;
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i);
    h = Math.imul(h, 16777619) >>> 0;
  }
  return h;
}

function parseCsvLine(line) {
  const fields = [];
  let cur = '';
  let inQuotes = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (inQuotes) {
      if (ch === '"' && line[i + 1] === '"') {
        cur += '"';
        i++;
      } else if (ch === '"') {
        inQuotes = false;
      } else {
        cur += ch;
      }
    } else if (ch === '"') {
      inQuotes = true;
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

async function fetchText(url) {
  console.error(`Fetching ${url} ...`);
  const res = await fetch(url);
  if (!res.ok) throw new Error(`HTTP ${res.status} for ${url}`);
  return await res.text();
}

function classifyGuild(spcd, meta) {
  const genus = (meta?.genus || '').toLowerCase();
  const softwood = meta?.sftwd === 'S';
  if (softwood) {
    if (genus === 'pinus' && ![129].includes(spcd)) return 'pitch_yellow_pine';
    return 'other_conifer';
  }
  if (genus === 'quercus' || genus === 'carya') return 'oak_hickory';
  if (spcd === 316 || genus === 'liquidambar' || genus === 'nyssa') return 'red_maple_sweetgum';
  if (
    genus === 'liriodendron' ||
    genus === 'betula' ||
    genus === 'populus' ||
    genus === 'prunus' ||
    genus === 'sassafras' ||
    genus === 'robinia' ||
    genus === 'ailanthus'
  ) {
    return 'birch_tulip_pioneer';
  }
  return 'beech_sugar_maple_tolerant';
}

// 1. Load REF_SPECIES.csv once.
const refText = await fetchText(`${BASE}/REF_SPECIES.csv`);
const refLines = refText.split(/\r?\n/);
const refHdr = parseCsvLine(refLines[0]);
const rIdx = (k) => refHdr.indexOf(k);
const speciesRef = new Map();
for (let i = 1; i < refLines.length; i++) {
  if (!refLines[i]) continue;
  const f = parseCsvLine(refLines[i]);
  const spcd = Math.round(Number(f[rIdx('SPCD')]));
  if (!Number.isFinite(spcd)) continue;
  speciesRef.set(spcd, {
    genus: f[rIdx('GENUS')],
    sftwd: f[rIdx('SFTWD_HRDWD')],
    carbonRatio: Number(f[rIdx('CARBON_RATIO_LIVE')]) || 0.47,
  });
}

const eventHeader = [
  'event_id', 'state', 'location_id', 'split', 'regime', 'dstrbcd1', 'trtcd1',
  'invyr_1', 'invyr_2', 'remper_yr', 'stand_age_1',
  'agb_c_1_mg_ha', 'agb_c_2_mg_ha', 'stems_1_ha', 'stems_2_ha',
  'mort_stems_ha', 'mort_agb_c_mg_ha', 'cut_stems_ha', 'cut_agb_c_mg_ha', 'recruit_stems_ha',
].join(',');

const cohortHeader = [
  'event_id', 'visit', 'guild', 'stems_ha', 'agb_c_mg_ha', 'bg_c_mg_ha', 'foliage_c_mg_ha', 'mean_dbh_cm',
].join(',');

const allEventRows = [];
const allCohortRows = [];
const summaryCounts = {
  fire: { dev: 0, held: 0 },
  wind: { dev: 0, held: 0 },
  harvest: { dev: 0, held: 0 },
};

for (const st of STATES) {
  const [plotText, condText] = await Promise.all([
    fetchText(`${BASE}/${st}_PLOT.csv`),
    fetchText(`${BASE}/${st}_COND.csv`),
  ]);

  const plotLines = plotText.split(/\r?\n/);
  const pHdr = parseCsvLine(plotLines[0]);
  const pIdx = (k) => pHdr.indexOf(k);
  const plotsByCn = new Map();
  for (let i = 1; i < plotLines.length; i++) {
    if (!plotLines[i]) continue;
    const f = parseCsvLine(plotLines[i]);
    const cn = f[pIdx('CN')];
    if (!cn) continue;
    plotsByCn.set(cn, {
      cn,
      prevCn: f[pIdx('PREV_PLT_CN')] || '',
      invyr: Number(f[pIdx('INVYR')]),
      stateCd: Number(f[pIdx('STATECD')]),
      unitCd: Number(f[pIdx('UNITCD')]),
      countyCd: Number(f[pIdx('COUNTYCD')]),
      plot: Number(f[pIdx('PLOT')]),
      statusCd: Number(f[pIdx('PLOT_STATUS_CD')]),
      remper: Number(f[pIdx('REMPER')]),
    });
  }

  const condLines = condText.split(/\r?\n/);
  const cHdr = parseCsvLine(condLines[0]);
  const cIdx = (k) => cHdr.indexOf(k);
  const condsByPlt = new Map();
  for (let i = 1; i < condLines.length; i++) {
    if (!condLines[i]) continue;
    const f = parseCsvLine(condLines[i]);
    const pcn = f[cIdx('PLT_CN')];
    if (!pcn) continue;
    const rec = {
      condStatus: Number(f[cIdx('COND_STATUS_CD')]),
      prop: Number(f[cIdx('CONDPROP_UNADJ')]),
      stdAge: Number(f[cIdx('STDAGE')]),
      dstrb: [Number(f[cIdx('DSTRBCD1')]) || 0, Number(f[cIdx('DSTRBCD2')]) || 0, Number(f[cIdx('DSTRBCD3')]) || 0],
      trt: [Number(f[cIdx('TRTCD1')]) || 0, Number(f[cIdx('TRTCD2')]) || 0, Number(f[cIdx('TRTCD3')]) || 0],
    };
    if (!condsByPlt.has(pcn)) condsByPlt.set(pcn, []);
    condsByPlt.get(pcn).push(rec);
  }

  const singleForested = (pcn) => {
    const list = condsByPlt.get(pcn);
    if (!list) return null;
    const f = list.filter((c) => c.condStatus === 1 && c.prop >= 0.99);
    return f.length === 1 ? f[0] : null;
  };

  // Deduplicate to latest disturbed visit per (location_id, regime) so plots are spatially independent.
  const latestDist = new Map();
  for (const p2 of plotsByCn.values()) {
    if (p2.statusCd !== 1 || !p2.prevCn || p2.invyr < 2005) continue;
    if (!Number.isFinite(p2.remper) || p2.remper < 3.0 || p2.remper > 12.0) continue;
    const p1 = plotsByCn.get(p2.prevCn);
    if (!p1 || p1.statusCd !== 1 || p1.invyr < 2000) continue;
    const c1 = singleForested(p1.cn);
    const c2 = singleForested(p2.cn);
    if (!c1 || !c2) continue;

    const hasFire = c2.dstrb.some((d) => d >= 30 && d <= 32);
    const hasWind = c2.dstrb.includes(52);
    const hasHarvest = c2.trt.includes(10);
    // Keep clean single-agent disturbances (exclude simultaneous fire+harvest overlaps).
    const agentCount = Number(hasFire) + Number(hasWind) + Number(hasHarvest);
    if (agentCount !== 1) continue;
    const regime = hasFire ? 'fire' : hasWind ? 'wind' : 'harvest';
    const locId = `${p2.stateCd}-${p2.unitCd}-${p2.countyCd}-${p2.plot}`;
    const key = `${locId}:${regime}`;
    const prev = latestDist.get(key);
    if (!prev || p2.invyr > prev.p2.invyr) {
      latestDist.set(key, { st, locId, regime, p1, p2, c1, c2 });
    }
  }

  const neededCns = new Set();
  for (const item of latestDist.values()) {
    neededCns.add(item.p1.cn);
    neededCns.add(item.p2.cn);
  }
  console.error(`${st}: ${latestDist.size} single-agent disturbance visits selected.`);
  if (neededCns.size === 0) continue;

  const treeText = await fetchText(`${BASE}/${st}_TREE.csv`);
  const treeLines = treeText.split(/\r?\n/);
  const tHdr = parseCsvLine(treeLines[0]);
  const tIdx = (k) => tHdr.indexOf(k);
  const iPlt = tIdx('PLT_CN');
  const iStatus = tIdx('STATUSCD');
  const iPrevStatus = tIdx('PREV_STATUS_CD');
  const iPrevTre = tIdx('PREV_TRE_CN');
  const iSpcd = tIdx('SPCD');
  const iDia = tIdx('DIA');
  const iTpa = tIdx('TPA_UNADJ');
  const iCarbAg = tIdx('CARBON_AG');
  const iCarbBg = tIdx('CARBON_BG');
  const iDryFol = tIdx('DRYBIO_FOLIAGE');
  const iDryAg = tIdx('DRYBIO_AG');

  const visitStats = new Map();
  const emptyStats = () => ({
    agbC: 0, bgC: 0, foliageC: 0, stemsHa: 0,
    mortStemsHa: 0, mortAgbC: 0, cutStemsHa: 0, cutAgbC: 0, recruitStemsHa: 0,
    guilds: new Map(),
  });

  for (let i = 1; i < treeLines.length; i++) {
    const line = treeLines[i];
    if (!line) continue;
    const f = parseCsvLine(line);
    const pcn = f[iPlt];
    if (!neededCns.has(pcn)) continue;
    const status = Number(f[iStatus]);
    const prevStatus = Number(f[iPrevStatus]) || 0;
    const prevTre = f[iPrevTre] || '';
    const spcd = Math.round(Number(f[iSpcd]));
    const diaIn = Number(f[iDia]);
    const tpa = Number(f[iTpa]);
    if (!Number.isFinite(tpa) || tpa <= 0) continue;

    const stemsHa = tpa * PER_ACRE_TO_PER_HA;
    const meta = speciesRef.get(spcd);
    const cRatio = meta?.carbonRatio || 0.47;
    const carbAgLb = Number(f[iCarbAg]);
    const dryAgLb = Number(f[iDryAg]);
    const agbKg = Number.isFinite(carbAgLb) && carbAgLb > 0
      ? carbAgLb * LB_TO_KG
      : (Number.isFinite(dryAgLb) && dryAgLb > 0 ? dryAgLb * cRatio * LB_TO_KG : 0);
    const carbBgLb = Number(f[iCarbBg]);
    const bgKg = Number.isFinite(carbBgLb) && carbBgLb > 0 ? carbBgLb * LB_TO_KG : agbKg * 0.22;
    const dryFolLb = Number(f[iDryFol]);
    const folKg = Number.isFinite(dryFolLb) && dryFolLb > 0 ? dryFolLb * cRatio * LB_TO_KG : agbKg * 0.04;

    const agbMgHa = (agbKg * stemsHa) / 1000;
    const bgMgHa = (bgKg * stemsHa) / 1000;
    const folMgHa = (folKg * stemsHa) / 1000;

    if (!visitStats.has(pcn)) visitStats.set(pcn, emptyStats());
    const v = visitStats.get(pcn);

    if (status === 1 && Number.isFinite(diaIn) && diaIn >= 1.0 && agbMgHa > 0) {
      v.agbC += agbMgHa;
      v.bgC += bgMgHa;
      v.foliageC += folMgHa;
      v.stemsHa += stemsHa;
      if (!prevTre || prevStatus !== 1) v.recruitStemsHa += stemsHa;
      const guild = classifyGuild(spcd, meta);
      if (!v.guilds.has(guild)) {
        v.guilds.set(guild, { stemsHa: 0, agbC: 0, bgC: 0, foliageC: 0, diaWeighted: 0 });
      }
      const g = v.guilds.get(guild);
      g.stemsHa += stemsHa;
      g.agbC += agbMgHa;
      g.bgC += bgMgHa;
      g.foliageC += folMgHa;
      g.diaWeighted += diaIn * INCH_TO_CM * stemsHa;
    } else if (status === 2 && prevStatus === 1) {
      v.mortStemsHa += stemsHa;
      v.mortAgbC += agbMgHa;
    } else if (status === 3 && prevStatus === 1) {
      v.cutStemsHa += stemsHa;
      v.cutAgbC += agbMgHa;
    }
  }

  for (const item of [...latestDist.values()].sort((a, b) => a.locId.localeCompare(b.locId))) {
    const s1 = visitStats.get(item.p1.cn);
    const s2 = visitStats.get(item.p2.cn);
    if (!s1 || s1.stemsHa <= 0 || s1.agbC <= 0) continue;
    const s2Safe = s2 || emptyStats();
    const eventId = `${item.st}-${item.locId}-${item.p2.invyr}-${item.regime}`;
    const split = fnv1a(item.locId) % 2 === 0 ? 'development' : 'held_out';
    summaryCounts[item.regime][split === 'development' ? 'dev' : 'held']++;
    const standAge1 = Number.isFinite(item.c1.stdAge) && item.c1.stdAge > 0 ? Math.round(item.c1.stdAge) : 55;
    allEventRows.push([
      eventId, item.st, item.locId, split, item.regime, item.c2.dstrb[0], item.c2.trt[0],
      item.p1.invyr, item.p2.invyr, item.p2.remper.toFixed(2), standAge1,
      s1.agbC.toFixed(4), s2Safe.agbC.toFixed(4), s1.stemsHa.toFixed(2), s2Safe.stemsHa.toFixed(2),
      s2Safe.mortStemsHa.toFixed(2), s2Safe.mortAgbC.toFixed(4),
      s2Safe.cutStemsHa.toFixed(2), s2Safe.cutAgbC.toFixed(4), s2Safe.recruitStemsHa.toFixed(2),
    ].join(','));

    for (const [visit, stObj] of [[1, s1], [2, s2Safe]]) {
      for (const guild of [...stObj.guilds.keys()].sort()) {
        const g = stObj.guilds.get(guild);
        const meanDbh = g.stemsHa > 0 ? g.diaWeighted / g.stemsHa : 0;
        allCohortRows.push([
          eventId, visit, guild,
          g.stemsHa.toFixed(2), g.agbC.toFixed(4), g.bgC.toFixed(4), g.foliageC.toFixed(4), meanDbh.toFixed(2),
        ].join(','));
      }
    }
  }
}

allEventRows.sort();
allCohortRows.sort();
const eventsCsv = [eventHeader, ...allEventRows].join('\n') + '\n';
const cohortsCsv = [cohortHeader, ...allCohortRows].join('\n') + '\n';
fs.writeFileSync(path.join(outDir, 'events.csv'), eventsCsv);
fs.writeFileSync(path.join(outDir, 'cohorts.csv'), cohortsCsv);

console.log(JSON.stringify({
  outDir,
  counts: summaryCounts,
  totalEvents: allEventRows.length,
  sha256: {
    events: sha256(eventsCsv),
    cohorts: sha256(cohortsCsv),
  },
}, null, 2));

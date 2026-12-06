#!/usr/bin/env node
// Retrieve and curate USFS FIA repeat forest inventory and disturbance records for
// New Jersey (B2) plus NASA POWER daily meteorology for Central New Jersey.
//
// Source: USDA Forest Service Forest Inventory and Analysis (FIA) DataMart
//   https://apps.fs.usda.gov/fia/datamart/CSV/
// Terms of use: not confirmed (see PROVENANCE.md); U.S. government works are in general not subject to copyright (17 U.S.C. § 105).
// Public plot coordinates are fuzzed and swapped per 7 U.S.C. § 2276.
//
// Usage: node scripts/data/fetch-fia-inventory.mjs
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

const root = path.join(path.dirname(new URL(import.meta.url).pathname), '..');
const outDir = path.join(root, 'data', 'sites', 'fia-nj');
fs.mkdirSync(outDir, { recursive: true });

const STATE = 'NJ';
const BASE = 'https://apps.fs.usda.gov/fia/datamart/CSV';
const LB_TO_KG = 0.45359237;
const ACRE_TO_HA = 0.40468564224;
const PER_ACRE_TO_PER_HA = 1 / ACRE_TO_HA; // 2.471053814671653
const INCH_TO_CM = 2.54;
const FT_TO_M = 0.3048;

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

// Parse a single CSV line handling double-quoted fields.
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

// Map FIA species code + REF_SPECIES metadata into six Eastern US ecological guilds.
function classifyGuild(spcd, meta) {
  const genus = (meta?.genus || '').toLowerCase();
  const softwood = meta?.sftwd === 'S';
  if (softwood) {
    // Fire-adapted yellow/hard pines (pitch, shortleaf, Virginia, loblolly, Scotch, red pine).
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

// 1. Load REF_SPECIES.csv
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
    common: f[rIdx('COMMON_NAME')],
    sci: f[rIdx('SCIENTIFIC_NAME')],
    genus: f[rIdx('GENUS')],
    sftwd: f[rIdx('SFTWD_HRDWD')],
    carbonRatio: Number(f[rIdx('CARBON_RATIO_LIVE')]) || 0.47,
  });
}

// 2. Load NJ_PLOT.csv
const plotText = await fetchText(`${BASE}/${STATE}_PLOT.csv`);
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
    lat: Number(f[pIdx('LAT')]),
    lon: Number(f[pIdx('LON')]),
    elevFt: Number(f[pIdx('ELEV')]),
  });
}

// 3. Load NJ_COND.csv — identify single-condition 100% forested plots and disturbances/treatments.
const condText = await fetchText(`${BASE}/${STATE}_COND.csv`);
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

function singleForestedCond(pcn) {
  const list = condsByPlt.get(pcn);
  if (!list) return null;
  const forested = list.filter((c) => c.condStatus === 1 && c.prop >= 0.99);
  return forested.length === 1 ? forested[0] : null;
}

// Select the most recent valid single-condition forested remeasurement pair per unique plot location
// (for spatially independent B3 succession evaluation), plus collect all fire/wind/harvest
// remeasurement pairs across 2005–2025 into `disturbances.csv` for B4–B6.
const latestByLoc = new Map();
const allDisturbedPairs = [];
for (const p2 of plotsByCn.values()) {
  if (p2.statusCd !== 1 || !p2.prevCn || p2.invyr < 2005) continue;
  if (!Number.isFinite(p2.remper) || p2.remper < 3.0 || p2.remper > 12.0) continue;
  const p1 = plotsByCn.get(p2.prevCn);
  if (!p1 || p1.statusCd !== 1 || p1.invyr < 2000) continue;
  const c1 = singleForestedCond(p1.cn);
  const c2 = singleForestedCond(p2.cn);
  if (!c1 || !c2) continue;
  const locId = `${p2.stateCd}-${p2.unitCd}-${p2.countyCd}-${p2.plot}`;
  const pair = { locId, p1, p2, c1, c2 };
  const existing = latestByLoc.get(locId);
  if (!existing || p2.invyr > existing.p2.invyr) {
    latestByLoc.set(locId, pair);
  }
  const hasFire = c2.dstrb.some((d) => d >= 30 && d <= 32);
  const hasWind = c2.dstrb.includes(52);
  const hasHarvest = c2.trt.includes(10);
  if (hasFire || hasWind || hasHarvest) {
    allDisturbedPairs.push(pair);
  }
}

const neededPltCns = new Set();
for (const pair of latestByLoc.values()) {
  neededPltCns.add(pair.p1.cn);
  neededPltCns.add(pair.p2.cn);
}
for (const pair of allDisturbedPairs) {
  neededPltCns.add(pair.p1.cn);
  neededPltCns.add(pair.p2.cn);
}
console.error(`Selected ${latestByLoc.size} spatially independent remeasured forested locations and ${allDisturbedPairs.length} fire/wind/harvest remeasurement visits.`);

// 4. Load NJ_TREE.csv and aggregate per-visit live biomass, stems, basal area, mortality, recruitment, cut trees.
const treeText = await fetchText(`${BASE}/${STATE}_TREE.csv`);
const treeLines = treeText.split(/\r?\n/);
const tHdr = parseCsvLine(treeLines[0]);
const tIdx = (k) => tHdr.indexOf(k);

const visitStats = new Map();
const emptyStats = () => ({
  agbC: 0,
  bgC: 0,
  foliageC: 0,
  stemsHa: 0,
  baM2Ha: 0,
  mortStemsHa: 0,
  mortAgbC: 0,
  recruitStemsHa: 0,
  recruitAgbC: 0,
  cutStemsHa: 0,
  guilds: new Map(),
});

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

for (let i = 1; i < treeLines.length; i++) {
  const line = treeLines[i];
  if (!line) continue;
  const f = parseCsvLine(line);
  const pcn = f[iPlt];
  if (!neededPltCns.has(pcn)) continue;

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
  const agbKgPerTree = Number.isFinite(carbAgLb) && carbAgLb > 0
    ? carbAgLb * LB_TO_KG
    : (Number.isFinite(dryAgLb) && dryAgLb > 0 ? dryAgLb * cRatio * LB_TO_KG : 0);
  const carbBgLb = Number(f[iCarbBg]);
  const bgKgPerTree = Number.isFinite(carbBgLb) && carbBgLb > 0 ? carbBgLb * LB_TO_KG : agbKgPerTree * 0.22;
  const dryFolLb = Number(f[iDryFol]);
  const folKgPerTree = Number.isFinite(dryFolLb) && dryFolLb > 0 ? dryFolLb * cRatio * LB_TO_KG : agbKgPerTree * 0.04;

  const agbMgHa = (agbKgPerTree * stemsHa) / 1000;
  const bgMgHa = (bgKgPerTree * stemsHa) / 1000;
  const folMgHa = (folKgPerTree * stemsHa) / 1000;

  if (!visitStats.has(pcn)) visitStats.set(pcn, emptyStats());
  const st = visitStats.get(pcn);

  if (status === 1 && Number.isFinite(diaIn) && diaIn >= 1.0 && agbMgHa > 0) {
    const diaM = (diaIn * INCH_TO_CM) / 100;
    const ba = Math.PI * (diaM / 2) ** 2 * stemsHa;
    st.agbC += agbMgHa;
    st.bgC += bgMgHa;
    st.foliageC += folMgHa;
    st.stemsHa += stemsHa;
    st.baM2Ha += ba;
    if (!prevTre || prevStatus !== 1) {
      st.recruitStemsHa += stemsHa;
      st.recruitAgbC += agbMgHa;
    }
    const guild = classifyGuild(spcd, meta);
    if (!st.guilds.has(guild)) {
      st.guilds.set(guild, { stemsHa: 0, agbC: 0, bgC: 0, foliageC: 0, diaWeighted: 0 });
    }
    const g = st.guilds.get(guild);
    g.stemsHa += stemsHa;
    g.agbC += agbMgHa;
    g.bgC += bgMgHa;
    g.foliageC += folMgHa;
    g.diaWeighted += diaIn * INCH_TO_CM * stemsHa;
  } else if (status === 2 && prevStatus === 1) {
    st.mortStemsHa += stemsHa;
    st.mortAgbC += agbMgHa;
  } else if (status === 3 && prevStatus === 1) {
    st.cutStemsHa += stemsHa;
  }
}

// 5. Build deterministic sorted CSV rows.
const sortedPairs = [...latestByLoc.values()].sort((a, b) => a.locId.localeCompare(b.locId));
const plotHeader = [
  'location_id', 'split', 'regime', 'county_cd', 'lat_fuzzed', 'lon_fuzzed', 'elev_m',
  'invyr_1', 'invyr_2', 'remper_yr', 'stand_age_1',
  'agb_c_1_mg_ha', 'agb_c_2_mg_ha', 'bg_c_1_mg_ha', 'bg_c_2_mg_ha',
  'stems_1_ha', 'stems_2_ha', 'ba_1_m2_ha', 'ba_2_m2_ha',
  'mort_stems_ha', 'mort_agb_c_mg_ha', 'recruit_stems_ha', 'recruit_agb_c_mg_ha',
  'cut_stems_ha', 'dstrbcd1', 'trtcd1',
].join(',');

const cohortHeader = [
  'location_id', 'visit', 'guild', 'stems_ha', 'agb_c_mg_ha', 'bg_c_mg_ha', 'foliage_c_mg_ha', 'mean_dbh_cm',
].join(',');

const plotRows = [plotHeader];
const cohortRows = [cohortHeader];
const counts = { total: 0, undisturbed: 0, fire: 0, wind: 0, harvest: 0, other_disturbed: 0, devUndist: 0, heldUndist: 0 };

for (const { locId, p1, p2, c1, c2 } of sortedPairs) {
  const s1 = visitStats.get(p1.cn);
  const s2 = visitStats.get(p2.cn);
  // Require live trees at opening visit so cohorts can be initialised from inventory.
  if (!s1 || !s2 || s1.stemsHa <= 0 || s1.agbC <= 0) continue;

  const hasFire = c2.dstrb.some((d) => d >= 30 && d <= 32);
  const hasWind = c2.dstrb.includes(52);
  const hasHarvest = c2.trt.includes(10) || s2.cutStemsHa > 0;
  const anyDist = c2.dstrb.some((d) => d > 0) || c2.trt.some((t) => t > 0) || s2.cutStemsHa > 0;

  let regime = 'undisturbed';
  if (hasFire) regime = 'fire';
  else if (hasHarvest) regime = 'harvest';
  else if (hasWind) regime = 'wind';
  else if (anyDist) regime = 'other_disturbed';

  const split = fnv1a(locId) % 2 === 0 ? 'development' : 'held_out';
  counts.total++;
  counts[regime]++;
  if (regime === 'undisturbed') {
    if (split === 'development') counts.devUndist++;
    else counts.heldUndist++;
  }

  const standAge1 = Number.isFinite(c1.stdAge) && c1.stdAge > 0 ? Math.round(c1.stdAge) : 50;
  const elevM = Number.isFinite(p2.elevFt) ? +(p2.elevFt * FT_TO_M).toFixed(1) : 30.0;

  plotRows.push([
    locId, split, regime, p2.countyCd,
    p2.lat.toFixed(4), p2.lon.toFixed(4), elevM,
    p1.invyr, p2.invyr, p2.remper.toFixed(2), standAge1,
    s1.agbC.toFixed(4), s2.agbC.toFixed(4), s1.bgC.toFixed(4), s2.bgC.toFixed(4),
    s1.stemsHa.toFixed(2), s2.stemsHa.toFixed(2), s1.baM2Ha.toFixed(4), s2.baM2Ha.toFixed(4),
    s2.mortStemsHa.toFixed(2), s2.mortAgbC.toFixed(4), s2.recruitStemsHa.toFixed(2), s2.recruitAgbC.toFixed(4),
    s2.cutStemsHa.toFixed(2), c2.dstrb[0], c2.trt[0],
  ].join(','));

  for (const [visit, st] of [[1, s1], [2, s2]]) {
    for (const guild of [...st.guilds.keys()].sort()) {
      const g = st.guilds.get(guild);
      const meanDbh = g.stemsHa > 0 ? g.diaWeighted / g.stemsHa : 0;
      cohortRows.push([
        locId, visit, guild,
        g.stemsHa.toFixed(2), g.agbC.toFixed(4), g.bgC.toFixed(4), g.foliageC.toFixed(4), meanDbh.toFixed(2),
      ].join(','));
    }
  }
}

const plotsCsv = plotRows.join('\n') + '\n';
const cohortsCsv = cohortRows.join('\n') + '\n';
fs.writeFileSync(path.join(outDir, 'plots.csv'), plotsCsv);
fs.writeFileSync(path.join(outDir, 'cohorts.csv'), cohortsCsv);

// Export all fire, wind, and harvest remeasurement visits across 2005–2025 for B4–B6 validation.
const distRows = [plotHeader];
const distCounts = { fire: 0, wind: 0, harvest: 0 };
const sortedDist = allDisturbedPairs.sort((a, b) =>
  a.locId.localeCompare(b.locId) || a.p2.invyr - b.p2.invyr
);
for (const { locId, p1, p2, c1, c2 } of sortedDist) {
  const s1 = visitStats.get(p1.cn);
  const s2 = visitStats.get(p2.cn);
  if (!s1 || !s2 || s1.stemsHa <= 0 || s1.agbC <= 0) continue;
  const hasFire = c2.dstrb.some((d) => d >= 30 && d <= 32);
  const hasWind = c2.dstrb.includes(52);
  const hasHarvest = c2.trt.includes(10) || s2.cutStemsHa > 0;
  const regime = hasFire ? 'fire' : hasHarvest ? 'harvest' : 'wind';
  distCounts[regime]++;
  const split = fnv1a(locId) % 2 === 0 ? 'development' : 'held_out';
  const standAge1 = Number.isFinite(c1.stdAge) && c1.stdAge > 0 ? Math.round(c1.stdAge) : 50;
  const elevM = Number.isFinite(p2.elevFt) ? +(p2.elevFt * FT_TO_M).toFixed(1) : 30.0;
  distRows.push([
    locId, split, regime, p2.countyCd,
    p2.lat.toFixed(4), p2.lon.toFixed(4), elevM,
    p1.invyr, p2.invyr, p2.remper.toFixed(2), standAge1,
    s1.agbC.toFixed(4), s2.agbC.toFixed(4), s1.bgC.toFixed(4), s2.bgC.toFixed(4),
    s1.stemsHa.toFixed(2), s2.stemsHa.toFixed(2), s1.baM2Ha.toFixed(4), s2.baM2Ha.toFixed(4),
    s2.mortStemsHa.toFixed(2), s2.mortAgbC.toFixed(4), s2.recruitStemsHa.toFixed(2), s2.recruitAgbC.toFixed(4),
    s2.cutStemsHa.toFixed(2), c2.dstrb[0], c2.trt[0],
  ].join(','));
}
const distCsv = distRows.join('\n') + '\n';
fs.writeFileSync(path.join(outDir, 'disturbances.csv'), distCsv);

// 6. Fetch NASA POWER daily weather for Central New Jersey (2004–2025).
const weatherUrl =
  'https://power.larc.nasa.gov/api/temporal/daily/point?parameters='
  + 'T2M_MIN,T2M_MAX,PRECTOTCORR,RH2M,ALLSKY_SFC_SW_DWN,WS2M'
  + '&community=AG&longitude=-74.55&latitude=39.95&start=20040101&end=20251231&format=CSV';
const weatherCsv = await fetchText(weatherUrl);
fs.writeFileSync(path.join(outDir, 'nasa-power-daily.csv'), weatherCsv);

console.log(JSON.stringify({
  outDir,
  counts,
  distCounts,
  sha256: {
    plots: sha256(plotsCsv),
    cohorts: sha256(cohortsCsv),
    disturbances: sha256(distCsv),
    weather: sha256(weatherCsv),
  },
}, null, 2));

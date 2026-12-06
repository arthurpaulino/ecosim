#!/usr/bin/env node
// Curate the two censuses of the one-hectare Forest of Seu Nico dynamics plot (Viçosa,
// Minas Gerais, Brazil) from its Darwin Core archive: every tree with its diameter,
// basal area and height in 2001 and 2010, and the soil and understory light of the
// hundred 10 x 10 m subplots in 2010.
//
// Source: Gastauer, Leyh and Meira-Neto (2015), "Tree Diversity and Dynamics of the
// Forest of Seu Nico, Viçosa, Minas Gerais, Brazil", Biodiversity Data Journal 3: e5425,
// doi:10.3897/BDJ.3.e5425; dataset doi:10.15468/4ckfsb (CC0 1.0), served by GBIF at
// https://orphans.gbif.org/BR/3e95aa8e-a40c-4d34-ad11-7560484f1ff9.zip.
// The archive is pinned by size and SHA-256; a different file stops the script.
//
// Every tree and every subplot of the archive is kept. Values are written as recorded;
// nothing is filled, converted or rounded. A measurement the archive does not hold for a
// census is left empty. The archive repeats a subplot's soil and light values on each of
// its trees and names the subplot in the remark; the script checks they agree and writes
// them once per subplot.
//
// The script prints counts and hashes only. It never prints a measurement.
//
// Usage: node scripts/data/fetch-seu-nico.mjs [CACHE_DIR]
//   CACHE_DIR holds the archive between runs (default: a directory under the system
//   temporary directory). A missing archive is downloaded (0.6 MB). Unpacking uses
//   node:zlib only.
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const URL_ARCHIVE = 'https://orphans.gbif.org/BR/3e95aa8e-a40c-4d34-ad11-7560484f1ff9.zip';
const ARCHIVE_BYTES = 612634;
const ARCHIVE_SHA256 = 'd4b8e95f57b32f07056c9347646dbe43b41d3daca3e0761d5dc8503f30b1681b';

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), '..');
const outDir = path.join(root, 'data/sites/vicosa-seu-nico');
const cacheDir = process.argv[2] ?? path.join(os.tmpdir(), 'ecosim-seu-nico');
const sha256 = (bytes) => crypto.createHash('sha256').update(bytes).digest('hex');

async function archive() {
  fs.mkdirSync(cacheDir, { recursive: true });
  const file = path.join(cacheDir, 'seu-nico-dwca.zip');
  if (!fs.existsSync(file)) {
    const response = await fetch(URL_ARCHIVE);
    if (!response.ok) throw new Error(`download failed: HTTP ${response.status}`);
    fs.writeFileSync(file, Buffer.from(await response.arrayBuffer()));
  }
  const bytes = fs.readFileSync(file);
  if (bytes.length !== ARCHIVE_BYTES || sha256(bytes) !== ARCHIVE_SHA256) {
    throw new Error(`${file} is not the pinned archive`);
  }
  return bytes;
}

// Members of a zip archive, read from its central directory.
function unzip(bytes) {
  let end = bytes.length - 22;
  while (end >= 0 && bytes.readUInt32LE(end) !== 0x06054b50) end -= 1;
  if (end < 0) throw new Error('not a zip archive');
  const count = bytes.readUInt16LE(end + 10);
  let at = bytes.readUInt32LE(end + 16);
  const members = new Map();
  for (let i = 0; i < count; i++) {
    if (bytes.readUInt32LE(at) !== 0x02014b50) throw new Error('bad zip directory');
    const method = bytes.readUInt16LE(at + 10);
    const packed = bytes.readUInt32LE(at + 20);
    const nameLength = bytes.readUInt16LE(at + 28);
    const extraLength = bytes.readUInt16LE(at + 30);
    const commentLength = bytes.readUInt16LE(at + 32);
    const local = bytes.readUInt32LE(at + 42);
    const name = bytes.subarray(at + 46, at + 46 + nameLength).toString('utf8');
    const start = local + 30 + bytes.readUInt16LE(local + 26) + bytes.readUInt16LE(local + 28);
    const data = bytes.subarray(start, start + packed);
    if (method !== 0 && method !== 8) throw new Error(`${name}: unsupported compression`);
    members.set(name, method === 8 ? zlib.inflateRawSync(data) : Buffer.from(data));
    at += 46 + nameLength + extraLength + commentLength;
  }
  return members;
}

// Tab-separated text with optional double-quoted fields.
function table(text) {
  const rows = text
    .split(/\r?\n/)
    .filter((line) => line.length > 0)
    .map((line) => {
      const out = [];
      let cell = '';
      let quoted = false;
      for (let i = 0; i < line.length; i++) {
        const ch = line[i];
        if (quoted) {
          if (ch === '"' && line[i + 1] === '"') {
            cell += '"';
            i += 1;
          } else if (ch === '"') quoted = false;
          else cell += ch;
        } else if (ch === '"') quoted = true;
        else if (ch === '\t') {
          out.push(cell);
          cell = '';
        } else cell += ch;
      }
      out.push(cell);
      return out;
    });
  const head = rows[0];
  return rows.slice(1).map((r) => Object.fromEntries(head.map((name, i) => [name, r[i] ?? ''])));
}

// Measurement type of the archive -> column. Tree measurements gain the census year.
const TREE = {
  'diameter at breast height': ['dbh', 'm'],
  'basal area. calculated from circumference at breast height': ['basal_area', 'm^2'],
  'estimation of tree height': ['height', 'm'],
};
const SUBPLOT = {
  'canpoy openness': ['canopy_openness_pct', 'Percentage'],
  'effective leaf area index integrated over the zenith angles 0 to 60 degree': ['lai_effective_0_60', 'dimensionless'],
  'effective leaf area index integrated over the zenith angles 0 to 75 degree': ['lai_effective_0_75', 'dimensionless'],
  'absolute amount of diffuse radiation found below the canopy and the topographic mask': ['below_canopy_diffuse_mol_m2_d', 'mol/m^2/d'],
  'absolute amount of direct (beam) radiation found below the canopy and the topographic mask': ['below_canopy_direct_mol_m2_d', 'mol/m^2/d'],
  'absolute amount of total radiation found below the canopy and the topographic mask': ['below_canopy_total_mol_m2_d', 'mol/m^2/d'],
  'soil acidity (pH), mean from 3 repetitions': ['soil_ph', 'dimensionless'],
  'soil nitrogen availability, mean from 3 repetitions': ['soil_n_dag_kg', 'dag/kg'],
  'soil organic matter, mean from 3 repetitions': ['soil_organic_matter_dag_kg', 'dag/kg'],
  'soil phosphorus availability, mean from 3 repetitions': ['soil_p_mg_dm3', 'mg/dm^3'],
  'remaining phosphorus in soil, mean from 3 repetitions': ['soil_p_remaining_mg_l', 'mg/L'],
  'soil potassium availability, mean from 3 repetitions': ['soil_k_mg_dm3', 'mg/dm^3'],
  'calcium availability in soil, mean from 3 repetitions': ['soil_ca_cmolc_dm3', 'cmolc/dm^3'],
  'magnesium availability in soil, mean from 3 repetitions': ['soil_mg_cmolc_dm3', 'cmolc/dm^3'],
  'soil aluminium availability, mean from 3 repetitions': ['soil_al_cmolc_dm3', 'cmolc/dm^3'],
  'potential acidity of soil (H+AL), mean from 3 repetitions': ['soil_h_al_cmolc_dm3', 'cmolc/dm^3'],
  'interchangeable bases of soil, mean from 3 repetitions': ['soil_sum_of_bases_cmolc_dm3', 'cmolc/dm^3'],
  'effective cation exchange capacity of soil, mean from 3 repetitions': ['soil_cec_effective_cmolc_dm3', 'cmolc/dm^3'],
  'cation exchange capacity at pH 7.0, mean from 3 repetitions': ['soil_cec_ph7_cmolc_dm3', 'cmolc/dm^3'],
  'saturation of bases in soil, mean from 3 repetitions': ['soil_base_saturation_pct', 'percentage'],
  'saturation of aluminium in soil, mean from 3 repetitions': ['soil_al_saturation_pct', 'percentage'],
};
const CENSUS = { 2001: '2001', 2010: '2010' };

const members = unzip(await archive());
const text = (name) => {
  if (!members.has(name)) throw new Error(`the archive has no ${name}`);
  return members.get(name).toString('utf8');
};
const occurrences = table(text('occurrence.txt'));
const measurements = table(text('measurementorfact.txt'));

const trees = new Map();
for (const o of occurrences) {
  if (trees.has(o.id)) throw new Error(`tree ${o.id} listed twice`);
  if (!/^FSN_Plot_\d{3}$/.test(o.occurrenceRemarks)) throw new Error(`tree ${o.id}: no subplot`);
  trees.set(o.id, {
    tree_id: o.id,
    subplot: o.occurrenceRemarks.slice(-3),
    taxon: o.scientificName,
    authorship: o.scientificNameAuthorship,
    family: o.family,
    first_recorded: o.eventDate.slice(0, 4),
  });
}
const subplots = new Map();
const censusDates = new Map();
const mismatched = new Map();
for (const m of measurements) {
  const tree = trees.get(m.id);
  if (!tree) throw new Error(`measurement of an unlisted tree ${m.id}`);
  const year = m.measurementDeterminedDate.slice(0, 4);
  if (TREE[m.measurementType]) {
    const [column, unit] = TREE[m.measurementType];
    if (m.measurementUnit !== unit || !CENSUS[year]) throw new Error(`tree ${m.id}: unexpected unit or year`);
    const key = `${column}_${CENSUS[year]}`;
    if (tree[key] !== undefined) throw new Error(`tree ${m.id}: ${key} given twice`);
    tree[key] = m.measurementValue;
    censusDates.set(m.measurementDeterminedDate, (censusDates.get(m.measurementDeterminedDate) ?? 0) + 1);
  } else if (SUBPLOT[m.measurementType]) {
    const [column, unit] = SUBPLOT[m.measurementType];
    if (m.measurementUnit !== unit || year !== '2010') throw new Error(`subplot value of ${m.id}: unexpected unit or year`);
    // The remark names the subplot the value belongs to. Two trees carry the values of
    // a neighbouring subplot; the tree keeps the subplot of its own record.
    const named = m.measurementRemarks.match(/^FSN_Plot_(\d{3})_/)?.[1];
    if (!named) throw new Error(`subplot value of ${m.id}: no subplot in the remark`);
    if (named !== tree.subplot) mismatched.set(m.id, `${tree.subplot} carries ${named}`);
    const subplot = subplots.get(named) ?? { subplot: named };
    if (subplot[column] !== undefined && subplot[column] !== m.measurementValue) {
      throw new Error(`subplot ${named}: two values of ${column}`);
    }
    subplot[column] = m.measurementValue;
    subplots.set(named, subplot);
  } else throw new Error(`unmapped measurement type: ${m.measurementType}`);
}

const cell = (v) => {
  const s = String(v ?? '');
  return /[",\n\r]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s;
};
function write(name, columns, rows) {
  const body = [columns.join(','), ...rows.map((r) => columns.map((c) => cell(r[c])).join(','))].join('\n') + '\n';
  fs.mkdirSync(outDir, { recursive: true });
  fs.writeFileSync(path.join(outDir, name), body);
  console.log(`${name}\t${rows.length} rows\t${sha256(body)}`);
}

const treeColumns = ['tree_id', 'subplot', 'taxon', 'authorship', 'family', 'first_recorded'];
for (const [column] of Object.values(TREE)) for (const year of Object.values(CENSUS)) treeColumns.push(`${column}_${year}`);
const treeRows = [...trees.values()].sort((a, b) => a.tree_id.localeCompare(b.tree_id));
write('trees.csv', treeColumns.map((c) => (/^(dbh|height)_/.test(c) ? `${c}_m` : /^basal_area_/.test(c) ? `${c}_m2` : c)),
  treeRows.map((t) => Object.fromEntries(treeColumns.map((c) => [/^(dbh|height)_/.test(c) ? `${c}_m` : /^basal_area_/.test(c) ? `${c}_m2` : c, t[c]]))));

const subplotColumns = ['subplot', ...Object.values(SUBPLOT).map(([column]) => column)];
const subplotRows = [...subplots.values()].sort((a, b) => a.subplot.localeCompare(b.subplot));
for (const s of subplotRows) for (const c of subplotColumns) if (s[c] === undefined) throw new Error(`subplot ${s.subplot}: no ${c}`);
write('subplots.csv', subplotColumns, subplotRows);

const both = treeRows.filter((t) => t.dbh_2001 !== undefined && t.dbh_2010 !== undefined).length;
const first = treeRows.filter((t) => t.dbh_2001 !== undefined && t.dbh_2010 === undefined).length;
const second = treeRows.filter((t) => t.dbh_2001 === undefined && t.dbh_2010 !== undefined).length;
const neither = treeRows.length - both - first - second;
console.log(`trees: ${treeRows.length}; diameter at both censuses ${both}, 2001 only ${first}, 2010 only ${second}, neither ${neither}`);
console.log(`taxa: ${new Set(treeRows.map((t) => t.taxon)).size}; subplots: ${subplotRows.length}; subplots with trees: ${new Set(treeRows.map((t) => t.subplot)).size}`);
console.log(`trees whose subplot values name another subplot: ${[...mismatched].map(([id, s]) => `${id} (${s})`).join(', ') || 'none'}`);
console.log(`dates on tree measurements: ${[...censusDates].sort().map(([d, n]) => `${d} (${n})`).join(', ')}`);
for (const [, [column]] of Object.entries(SUBPLOT).slice(0, 6)) {
  console.log(`distinct values of ${column}: ${new Set(subplotRows.map((s) => s[column])).size}`);
}

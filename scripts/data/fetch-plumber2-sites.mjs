#!/usr/bin/env node
// Retrieve tower-measured weather and fluxes for `nature physiology-check` (roadmap item A2,
// protocol flux-site-engine-et).
//
//   node scripts/data/fetch-plumber2-sites.mjs [SITE ...]
//
// Source: PLUMBER2 v1.0 (Ukkola et al. 2022, Earth Syst. Sci. Data 14, 449–461,
// doi:10.25914/5fdb0902607e1, CC-BY-4.0), read over OPeNDAP from the NCI THREDDS server. No
// registration is needed. Every site file holds gap-filled half-hourly or hourly weather
// measured at the tower, including rain, a MODIS leaf area index and the measured latent
// heat flux. The script never prints a flux value, so held-out sites stay unexamined until
// the frozen protocol is scored.
import fs from 'node:fs';
import path from 'node:path';

const BASE = 'https://thredds.nci.org.au/thredds/dodsC/ks32/CLEX_Data/PLUMBER2/v1-0';
const out = path.join(path.dirname(new URL(import.meta.url).pathname), '..', 'data', 'observations', 'plumber2');

// Site, role, regime, file stem, scored year. Development sites were examined in the two
// earlier tests; held-out sites were scored once in the third test. Held-out sites were chosen by vegetation and climate alone, before any of
// their fluxes were read: no snow, no crops, no winter-deciduous canopy, three or more years.
// Each held-out site is scored on the last year in its file.
const SITES = [
  ['AU-ASM', 'development', 'water_limited', 'AU-ASM_2011-2017_OzFlux', 2014],
  ['AU-Dry', 'development', 'water_limited', 'AU-Dry_2011-2015_OzFlux', 2014],
  ['US-SRM', 'development', 'water_limited', 'US-SRM_2004-2014_FLUXNET2015', 2014],
  ['US-Ton', 'development', 'water_limited', 'US-Ton_2001-2014_FLUXNET2015', 2014],
  ['US-Whs', 'development', 'water_limited', 'US-Whs_2008-2014_FLUXNET2015', 2014],
  ['AU-How', 'development', 'water_limited', 'AU-How_2003-2017_OzFlux', 2014],
  ['AU-DaS', 'development', 'water_limited', 'AU-DaS_2010-2017_OzFlux', 2014],
  ['GF-Guy', 'development', 'energy_limited', 'GF-Guy_2004-2014_FLUXNET2015', 2014],
  ['US-Wkg', 'held_out', 'water_limited', 'US-Wkg_2005-2014_FLUXNET2015', 2014],
  ['AU-Stp', 'held_out', 'water_limited', 'AU-Stp_2010-2017_OzFlux', 2017],
  ['AU-Cpr', 'held_out', 'water_limited', 'AU-Cpr_2011-2017_OzFlux', 2017],
  ['FR-Pue', 'held_out', 'water_limited', 'FR-Pue_2000-2014_FLUXNET2015', 2014],
  ['AU-Rob', 'held_out', 'energy_limited', 'AU-Rob_2014-2017_OzFlux', 2017],
  ['BR-Sa3', 'held_out', 'energy_limited', 'BR-Sa3_2001-2003_FLUXNET2015', 2003],
  // Final sites of protocol flux-site-engine-et, chosen by the same rule on 6 December 2026.
  ['AU-Gin', 'final', 'water_limited', 'AU-Gin_2012-2017_OzFlux', 2017],
  ['AU-GWW', 'final', 'water_limited', 'AU-GWW_2013-2017_OzFlux', 2017],
  ['AU-TTE', 'final', 'water_limited', 'AU-TTE_2013-2017_OzFlux', 2017],
  ['US-SRG', 'final', 'water_limited', 'US-SRG_2009-2014_FLUXNET2015', 2014],
  ['US-Var', 'final', 'water_limited', 'US-Var_2001-2014_FLUXNET2015', 2014],
  ['IT-Noe', 'final', 'water_limited', 'IT-Noe_2004-2014_FLUXNET2015', 2014],
  ['AU-Ctr', 'final', 'energy_limited', 'AU-Ctr_2010-2017_OzFlux', 2017],
  ['AU-Cow', 'final', 'energy_limited', 'AU-Cow_2010-2015_OzFlux', 2015],
];

const only = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });

async function text(url) {
  for (let attempt = 0; ; attempt++) {
    try {
      const response = await fetch(url);
      if (!response.ok) throw new Error(`${response.status} ${url}`);
      return await response.text();
    } catch (error) {
      if (attempt === 3) throw error;
      await new Promise((r) => setTimeout(r, 5000 * (attempt + 1)));
    }
  }
}

// OPeNDAP ASCII: a header up to a dashed line, then one block per variable.
async function arrays(file, query) {
  const body = (await text(`${BASE}/${file}.ascii?${query}`)).split(/-{20,}\n/)[1];
  const found = {};
  let name = null;
  for (const line of body.split('\n')) {
    if (!line.trim()) continue;
    const head = line.match(/^(\w+)(?:\.\w+)?(?:\[\d+\])+$/);
    if (head) {
      name = head[1];
      found[name] = [];
    } else if (name) {
      const at = line.indexOf('], ');
      for (const v of (at < 0 ? line : line.slice(at + 3)).split(', ')) found[name].push(Number(v));
    }
  }
  return found;
}
const grid = (name, a, b, stride = 1) => `${name}.${name}[${a}:${stride}:${b}][0][0]`;

const leap = (y) => (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0;
const iso = (ms) => new Date(ms).toISOString().slice(0, 10);

const rows = [];
for (const [site, role, regime, stem, year] of SITES) {
  if (only.length && !only.includes(site)) continue;
  const met = `Met/${stem}_Met.nc`;
  const flux = `Flux/${stem}_Flux.nc`;
  const das = await text(`${BASE}/${met}.das`);
  if (!das.includes('creativecommons.org/licenses/by/4.0')) throw new Error(`${site}: licence`);
  const units = das.match(/String units "seconds since (\d{4})-01-01 00:00:00"/);
  if (!units) throw new Error(`${site}: time units`);
  const firstYear = Number(units[1]);
  for (const [name, unit] of [['Tair', 'K'], ['Qair', 'kg/kg'], ['Psurf', 'Pa'], ['Wind', 'm/s'], ['SWdown', 'W/m2'], ['Precip', 'kg/m2/s']]) {
    const block = das.slice(das.indexOf(`\n    ${name} {`));
    if (!block.startsWith(`\n    ${name} {\n        String units "${unit}"`)) throw new Error(`${site}: ${name} units`);
  }
  const dds = await text(`${BASE}/${flux}.dds`);
  const steps = Number(dds.match(/time\[time = (\d+)\]/)[1]);
  const corrected = dds.includes('} Qle_cor;');
  const scalars = await arrays(met, 'time[0:1:1],latitude.latitude,longitude.longitude,elevation.elevation,canopy_height.canopy_height,reference_height.reference_height');
  const step = scalars.time[1] - scalars.time[0];
  if (step !== 1800 && step !== 3600) throw new Error(`${site}: time step ${step}`);
  const perHour = 3600 / step;
  const perDay = 24 * perHour;
  if (steps % perDay) throw new Error(`${site}: partial day`);
  const igbp = ((await text(`${BASE}/${met}.ascii?IGBP_veg_short`)).match(/IGBP_veg_short, "([A-Z]{3})\s*"/) ?? [])[1];
  if (!igbp) throw new Error(`${site}: vegetation class`);
  const [lat, lon, elevation, height, reference] = ['latitude', 'longitude', 'elevation', 'canopy_height', 'reference_height'].map((k) => scalars[k][0]);

  // Index range of the spin-up year and the scored year.
  let a = 0;
  for (let y = firstYear; y < year - 1; y++) a += (leap(y) ? 366 : 365) * perDay;
  const n = ((leap(year - 1) ? 366 : 365) + (leap(year) ? 366 : 365)) * perDay;
  if (year - 1 < firstYear || a + n > steps) throw new Error(`${site}: ${year - 1}–${year} not in the file`);
  const m = await arrays(met, ['Tair', 'Qair', 'Psurf', 'Wind', 'SWdown', 'Precip'].map((v) => grid(v, a, a + n - 1)).join(','));
  for (const v of Object.values(m)) {
    if (v.length !== n || v.some((x) => !Number.isFinite(x) || x <= -9000)) throw new Error(`${site}: weather gap`);
  }

  // The files use local standard time. Recover the offset from UTC from the clock time of
  // solar noon, which is 12 h + offset − longitude / 15. Solar noon is taken as the midpoint
  // between the morning and evening times at which the mean daily course of shortwave
  // crosses 5% of its peak. The midpoint is not moved by afternoon cloud, which pulled the
  // shortwave centroid half an hour early at one rainforest site.
  const course = new Array(perDay).fill(0);
  for (let i = 0; i < n; i++) course[i % perDay] += m.SWdown[i];
  const level = 0.05 * Math.max(...course);
  let [rise, set] = [null, null];
  for (let i = 0; i + 1 < perDay; i++) {
    const [p, q] = [course[i], course[i + 1]];
    if (rise === null && p < level && q >= level) rise = (i + 0.5 + (level - p) / (q - p)) / perHour;
    if (p >= level && q < level) set = (i + 0.5 + (p - level) / (p - q)) / perHour;
  }
  if (rise === null || set === null || set <= rise) throw new Error(`${site}: daily course of shortwave`);
  const offset = Math.round(((rise + set) / 2 - 12 + lon / 15) * 2) / 2;
  // Relative humidity from specific humidity and pressure (Tetens saturation pressure). The
  // files' own RH and VPD fields are labelled "%" and "hPa" but are not in those units at
  // every site, so they are not used.
  const humidity = m.Tair.map((kelvin, i) => {
    const vapour = (m.Qair[i] * m.Psurf[i]) / (0.622 + 0.378 * m.Qair[i]);
    const c = kelvin - 273.15;
    return (100 * vapour) / (610.78 * Math.exp((17.27 * c) / (c + 237.3)));
  });
  const localStart = Date.UTC(year - 1, 0, 1);
  const hourly = ['utc_start_s,air_c,relative_humidity_pct,wind_m_s,shortwave_w_m2,rain_mm'];
  const mean = (v, i) => { let s = 0; for (let k = 0; k < perHour; k++) s += v[i * perHour + k]; return s / perHour; };
  for (let i = 0; i < n / perHour; i++) {
    hourly.push([
      (localStart + i * 3600e3) / 1000 - offset * 3600,
      (mean(m.Tair, i) - 273.15).toFixed(2),
      Math.min(100, Math.max(1, mean(humidity, i))).toFixed(1),
      mean(m.Wind, i).toFixed(2),
      Math.max(0, mean(m.SWdown, i)).toFixed(1),
      (Math.max(0, mean(m.Precip, i)) * 3600).toFixed(3),
    ].join(','));
  }
  fs.writeFileSync(path.join(out, `${site}-hourly.csv`), hourly.join('\n') + '\n');

  // Every day in the file: measured latent heat, its energy-balance-corrected variant where
  // the file has one, leaf area index and tower rain.
  const f = await arrays(flux, [grid('Qle', 0, steps - 1), grid('Qle_qc', 0, steps - 1), ...(corrected ? [grid('Qle_cor', 0, steps - 1)] : [])].join(','));
  const day = await arrays(met, [grid('LAI', 0, steps - 1, perDay), grid('Precip', 0, steps - 1)].join(','));
  const days = steps / perDay;
  const daily = ['date,le_w_m2,le_corrected_w_m2,measured_fraction,lai,rain_mm'];
  const fileStart = Date.UTC(firstYear, 0, 1);
  let complete = 0;
  for (let d = 0; d < days; d++) {
    let [le, cor, measured, rain, okLe, okCor] = [0, 0, 0, 0, true, corrected];
    for (let i = d * perDay; i < (d + 1) * perDay; i++) {
      if (f.Qle[i] <= -9000) okLe = false; else le += f.Qle[i];
      if (corrected && f.Qle_cor[i] <= -9000) okCor = false; else if (corrected) cor += f.Qle_cor[i];
      if (f.Qle_qc[i] === 0) measured++;
      rain += Math.max(0, day.Precip[i]) * step;
    }
    if (okLe) complete++;
    daily.push([
      iso(fileStart + d * 86400e3),
      okLe ? (le / perDay).toFixed(3) : '',
      okCor ? (cor / perDay).toFixed(3) : '',
      (measured / perDay).toFixed(3),
      day.LAI[d].toFixed(3),
      rain.toFixed(2),
    ].join(','));
  }
  fs.writeFileSync(path.join(out, `${site}-daily.csv`), daily.join('\n') + '\n');
  rows.push([site, role, regime, igbp, lat.toFixed(4), lon.toFixed(4), Math.round(elevation), height, reference, offset, year].join(','));
  console.log(`${site}: ${year - 1}–${year}, ${n / perHour} hours, UTC${offset >= 0 ? '+' : ''}${offset}, ${days} tower days (${complete} with a full flux record)`);
}
// Rows fetched now replace their earlier versions; the table keeps the order of SITES.
const table = path.join(out, 'sites.csv');
const header = 'site,role,regime,igbp,latitude_deg,longitude_deg,elevation_m,canopy_height_m,wind_height_m,utc_offset_h,scored_year';
const known = new Map(fs.existsSync(table) ? fs.readFileSync(table, 'utf8').trim().split('\n').slice(1).map((r) => [r.split(',')[0], r]) : []);
for (const row of rows) known.set(row.split(',')[0], row);
fs.writeFileSync(table, header + '\n' + SITES.map(([site]) => known.get(site)).filter(Boolean).join('\n') + '\n');

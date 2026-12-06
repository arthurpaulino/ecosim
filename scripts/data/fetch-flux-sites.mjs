#!/usr/bin/env node
// Retrieve the inputs for `nature physiology-check` (roadmap item A2).
//
//   node scripts/data/fetch-flux-sites.mjs ZENODO_DAILY_ZIP [SITE ...]
//
// ZENODO_DAILY_ZIP is `aggregated_daily.zip` from https://doi.org/10.5281/zenodo.13853409
// (CC-BY-4.0): tower latent heat flux and MODIS NDVI by day. Hourly weather comes from
// NASA POWER (MERRA-2 and CERES SYN1deg) at each tower's coordinates, because the Zenodo
// files carry no rainfall. The script never prints flux values, so held-out sites stay
// unexamined until the frozen protocol is scored.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const out = path.join(path.dirname(new URL(import.meta.url).pathname), '..', 'data', 'observations', 'flux-sites');

// Coordinates, elevation and approximate canopy height from the FLUXNET2015 site descriptions.
// `year` is fixed for the four sites scored in fluxnet-et-a2; elsewhere the last complete
// calendar year in the tower file is used.
const SITES = [
  ['AU-ASM', 'development', 'water_limited', -22.2828, 133.2493, 606, 6.5, 2014],
  ['AU-Dry', 'development', 'water_limited', -15.2588, 132.3706, 175, 12, 2014],
  ['US-SRM', 'development', 'water_limited', 31.8214, -110.8661, 1120, 2.5, 2014],
  ['US-Ton', 'development', 'water_limited', 38.4309, -120.966, 177, 9.4, 2014],
  ['US-Whs', 'held_out', 'water_limited', 31.7438, -110.0522, 1370, 1, null],
  ['AU-How', 'held_out', 'water_limited', -12.4943, 131.1523, 64, 15, null],
  ['ES-LJu', 'held_out', 'water_limited', 36.9266, -2.7521, 1600, 0.5, null],
  ['AU-DaS', 'held_out', 'water_limited', -14.1593, 131.3881, 53, 16, null],
  ['AU-Wom', 'held_out', 'energy_limited', -37.4222, 144.0944, 705, 25, null],
  ['GF-Guy', 'held_out', 'energy_limited', 5.2788, -52.9249, 48, 35, null],
];

const [zip, ...only] = process.argv.slice(2);
if (!zip) throw new Error('usage: fetch-flux-sites.mjs ZENODO_DAILY_ZIP [SITE ...]');
fs.mkdirSync(out, { recursive: true });

const leap = (y) => (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0;
const ymd = (d) => d.toISOString().slice(0, 10).replaceAll('-', '');

const rows = [];
for (const [site, role, regime, lat, lon, elevation, height, fixedYear] of SITES) {
  const daily = execFileSync('unzip', ['-p', zip, `${site}_daily.csv`], { encoding: 'utf8', maxBuffer: 1 << 28 })
    .replace(/^\uFEFF/, '').trim().split(/\r?\n/);
  if (daily[0] !== 'TIMESTAMP,LE,QC,TA,WS,RH,SW_IN,LW_IN,PA,NDVI') throw new Error(`${site}: unexpected columns`);
  const perYear = new Map();
  const kept = ['date,le_w_m2,qc,ndvi'];
  for (const line of daily.slice(1)) {
    const c = line.split(',');
    const year = Number(c[0].slice(0, 4));
    perYear.set(year, (perYear.get(year) ?? 0) + 1);
    kept.push([c[0], Number(c[1]).toFixed(3), Number(c[2]).toFixed(3), Number(c[9]).toFixed(4)].join(','));
  }
  const complete = [...perYear].filter(([y, n]) => n === (leap(y) ? 366 : 365)).map(([y]) => y);
  const year = fixedYear ?? Math.max(...complete);
  if (!complete.includes(year)) throw new Error(`${site}: ${year} is not a complete year`);
  if (complete.length < 3) throw new Error(`${site}: needs two other complete years for a climatology`);
  const offset = Math.round(lon / 15);
  rows.push([site, role, regime, lat, lon, elevation, height, offset, year].join(','));
  if (only.length && !only.includes(site)) continue;
  fs.writeFileSync(path.join(out, `${site}-daily.csv`), kept.join('\n') + '\n');

  // Local-standard-time year, expressed in UTC hours.
  const start = Date.UTC(year, 0, 1) - offset * 3600e3;
  const hours = (leap(year) ? 366 : 365) * 24;
  const url = 'https://power.larc.nasa.gov/api/temporal/hourly/point?parameters=T2M,RH2M,WS2M,ALLSKY_SFC_SW_DWN,PRECTOTCORR'
    + `&community=AG&longitude=${lon}&latitude=${lat}&start=${ymd(new Date(start - 86400e3))}`
    + `&end=${ymd(new Date(start + (hours + 24) * 3600e3))}&format=CSV&time-standard=UTC`;
  const text = await (await fetch(url)).text();
  const body = text.slice(text.indexOf('YEAR,MO,DY,HR')).trim().split('\n');
  if (body[0] !== 'YEAR,MO,DY,HR,T2M,RH2M,WS2M,ALLSKY_SFC_SW_DWN,PRECTOTCORR') throw new Error(`${site}: POWER columns`);
  const byHour = new Map();
  for (const line of body.slice(1)) {
    const [y, m, d, h, ...v] = line.split(',').map(Number);
    byHour.set(Date.UTC(y, m - 1, d, h), v);
  }
  const hourly = ['utc_start_s,air_c,relative_humidity_pct,wind_2m_m_s,shortwave_w_m2,rain_mm'];
  let filled = 0;
  let previous = null;
  for (let i = 0; i < hours; i++) {
    const at = start + i * 3600e3;
    let v = byHour.get(at);
    if (!v) throw new Error(`${site}: missing POWER hour ${new Date(at).toISOString()}`);
    if (v.some((x) => x === -999)) {
      // POWER marks unavailable source hours with -999. Hold the previous hour's value.
      if (!previous) throw new Error(`${site}: first hour unavailable`);
      v = v.map((x, k) => (x === -999 ? previous[k] : x));
      filled++;
    }
    previous = v;
    // CERES shortwave arrives as MJ m⁻² per hour.
    hourly.push([at / 1000, v[0], v[1], v[2], (Math.max(v[3], 0) * 1e6 / 3600).toFixed(1), v[4]].join(','));
  }
  fs.writeFileSync(path.join(out, `${site}-hourly-${year}.csv`), hourly.join('\n') + '\n');
  console.log(`${site}: ${year}, ${hours} hours (${filled} held from the previous hour), ${kept.length - 1} tower days`);
}
fs.writeFileSync(
  path.join(out, 'sites.csv'),
  'site,role,regime,latitude_deg,longitude_deg,elevation_m,canopy_height_m,utc_offset_h,scored_year\n' + rows.join('\n') + '\n',
);

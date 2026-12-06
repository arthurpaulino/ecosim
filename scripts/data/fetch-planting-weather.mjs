#!/usr/bin/env node
// Daily weather for a planting plan, from NASA POWER (MERRA-2 and CERES SYN1deg).
//
//   node scripts/data/fetch-planting-weather.mjs LAT_DEG LON_DEG UTC_OFFSET_H START_YYYY-MM-DD YEARS OUT_JSON
//
// Writes the forcing records a plan of `nature planting-report` reads: one per local
// day, from local midnight. The request carries the coordinates and dates only.
//
// The day's diffuse light and beam are held constant through daylight so that the day's
// horizontal energy equals the reported total, as scripts/data/make-courtyard.mjs does.
import fs from 'node:fs';
import crypto from 'node:crypto';

const [lat, lon, offset, startDay, yearCount, out] = process.argv.slice(2);
const LAT = Number(lat);
const LON = Number(lon);
const UTC_OFFSET_H = Number(offset);
const YEARS = Number(yearCount);
const first = /^(\d{4})-(\d{2})-(\d{2})$/.exec(startDay ?? '');
if (process.argv.length !== 8 || !first || ![LAT, LON, UTC_OFFSET_H].every(Number.isFinite)
    || !Number.isInteger(YEARS) || YEARS < 1 || YEARS > 40) {
  throw new Error('usage: node scripts/data/fetch-planting-weather.mjs LAT_DEG LON_DEG UTC_OFFSET_H START_YYYY-MM-DD YEARS OUT_JSON');
}
const PPFD_PER_J = 2.04;
const [y, m, d] = first.slice(1).map(Number);
const startLocal = Date.UTC(y, m - 1, d);
const endLocal = Date.UTC(y + YEARS, m - 1, d);
const ymd = (ms) => new Date(ms).toISOString().slice(0, 10).replaceAll('-', '');
const parameters = 'T2M,RH2M,WS2M,ALLSKY_SFC_SW_DWN,ALLSKY_SFC_SW_DIFF,PRECTOTCORR';
const url = `https://power.larc.nasa.gov/api/temporal/daily/point?parameters=${parameters}`
  + `&community=AG&longitude=${LON}&latitude=${LAT}&start=${ymd(startLocal)}&end=${ymd(endLocal - 86400e3)}&format=CSV`;
const response = await fetch(url);
if (!response.ok) throw new Error(`NASA POWER answered ${response.status}`);
const text = await response.text();
const lines = text.slice(text.indexOf('YEAR,')).trim().split(/\r?\n/);
if (lines[0] !== `YEAR,DOY,${parameters}`) throw new Error(`unexpected NASA POWER columns: ${lines[0]}`);

// Seconds of daylight and the integral of the sine of the sun's elevation over one day
// (the terms of FAO-56 equation 21).
function sineSeconds(dayOfYear) {
  const phi = (LAT * Math.PI) / 180;
  const dec = 0.409 * Math.sin((2 * Math.PI * dayOfYear) / 365 - 1.39);
  const sunset = Math.acos(Math.max(-1, Math.min(1, -Math.tan(phi) * Math.tan(dec))));
  return {
    daylight: (2 * sunset * 86400) / (2 * Math.PI),
    integral: (86400 / Math.PI) * (sunset * Math.sin(phi) * Math.sin(dec) + Math.cos(phi) * Math.cos(dec) * Math.sin(sunset)),
  };
}

const startUtc = (startLocal - UTC_OFFSET_H * 3600e3) / 1000;
const forcing = [];
let held = 0;
let previous = null;
for (const [i, line] of lines.slice(1).entries()) {
  let v = line.split(',').map(Number);
  if (v.slice(2).some((x) => x === -999)) {
    if (!previous) throw new Error('the first day has a missing value');
    v = v.map((x, k) => (x === -999 ? previous[k] : x));
    held += 1;
  }
  previous = v;
  const [, doy, airC, humidity, wind, global, diffuseRaw, rain] = v;
  const diffuse = Math.min(diffuseRaw, global);
  const { daylight, integral } = sineSeconds(doy);
  const at = startUtc + i * 86400;
  forcing.push({
    start: at,
    end: at + 86400,
    direct_normal_ppfd: +((((global - diffuse) * 1e6) / integral) * PPFD_PER_J).toFixed(1),
    diffuse_horizontal_ppfd: +(((diffuse * 1e6) / daylight) * PPFD_PER_J).toFixed(1),
    air: { dry_bulb_k: +(airC + 273.15).toFixed(2), relative_humidity: +(Math.min(humidity, 100) / 100).toFixed(4) },
    rain_m: +(rain / 1000).toFixed(5),
    wind_east_m_s: wind,
    wind_north_m_s: 0,
  });
}
if (forcing.length !== (endLocal - startLocal) / 86400e3) throw new Error('the reply does not cover every day asked for');
const rainMm = forcing.reduce((sum, f) => sum + f.rain_m * 1000, 0);
const body = JSON.stringify({
  protocol: 'planting-weather',
  source: `NASA POWER daily point data (community AG; ${parameters}), retrieved ${new Date().toISOString().slice(0, 10)}. `
    + 'Meteorology from MERRA-2, radiation from CERES SYN1deg; a grid value of about half a degree, not a gauge at the site.',
  latitude_deg: LAT,
  longitude_deg: LON,
  utc_offset_h: UTC_OFFSET_H,
  first_local_day: startDay,
  days_holding_the_previous_value: held,
  forcing,
});
fs.writeFileSync(out, body);
console.log(`${out}: ${forcing.length} days from ${startDay}, ${held} held, mean rain ${(rainMm / YEARS).toFixed(0)} mm/year, `
  + `${(body.length / 1e6).toFixed(2)} MB, SHA-256 ${crypto.createHash('sha256').update(body).digest('hex')}`);

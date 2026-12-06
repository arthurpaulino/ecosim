// Project PLUMBER2 FR-Pue 2003–07 OPeNDAP ASCII to the tower hourly format.
// Projection follows fetch-plumber2-sites.mjs with fixed local standard time.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';

const n = 1826 * 48;
const m = {};
let values;
for (const line of readFileSync(process.argv[2], 'utf8').split('\n')) {
  const field = line.match(/^(\w+)\[87648\]\[1\]\[1\]$/);
  if (field) {
    assert.ok(!m[field[1]]);
    values = m[field[1]] = [];
  } else if (line.startsWith('[')) {
    const [, i, raw] = line.match(/^\[(\d+)\]\[0\], (.+)$/);
    assert.equal(+i, values.length);
    assert.ok(Number.isFinite(+raw) && +raw > -9000);
    values.push(+raw);
  }
}
for (const k of ['Tair','Qair','Psurf','SWdown','Precip','Wind']) assert.equal(m[k].length, n);
const perHour = 2, offset = 1, year = 2004;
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
// Detect any calendar shift against the previously archived local daily series.
const days = readFileSync(new URL('../data/observations/plumber2/FR-Pue-daily.csv',import.meta.url),'utf8')
  .split('\n').filter(line => /^200[3-7]-/.test(line));
assert.equal(days.length,1826);
for (const [d,row] of days.entries()) {
  const fields = row.split(',');
  assert.equal(fields[0],new Date(localStart+d*86400000).toISOString().slice(0,10));
  const rain = m.Precip.slice(d*48,d*48+48).reduce((s,x)=>s+Math.max(x,0)*1800,0);
  assert.ok(Math.abs(rain-Number(fields[5]))<0.00501,fields[0]);
}
console.log(hourly.join('\n'));

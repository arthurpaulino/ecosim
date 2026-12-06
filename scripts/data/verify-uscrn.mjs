// Compare a bundled projection with original daily01 station-year files in a local directory.
// Preserve source precision and require the entire declared station/date roster.
import { readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { basename, join } from 'node:path';

const [projection, directory] = process.argv.slice(2);
const windows = {
  'uscrn-regional-aug-oct-2026.csv': [20260731, 20261031],
  'uscrn-regional-july-2026.csv': [20260630, 20260731],
  'uscrn-regional-spring-2023.csv': [20230401, 20230531],
  'uscrn-regional-june-2023.csv': [20230531, 20230630],
  'uscrn-transfer-june-2023.csv': [20230531, 20230630],
  'uscrn-regional-june-2024.csv': [20240531, 20240630],
  'uscrn-regional-june-2025.csv': [20250531, 20250630],
  'uscrn-profile-june-2025.csv': [20250531, 20250630],
  'uscrn-regional-june-2026.csv': [20260531, 20260630],
  'uscrn-temperature-june-2024.csv': [20240531, 20240630],
  'uscrn-temperature-june-2025.csv': [20250531, 20250630],
  'uscrn-temperature-june-2026.csv': [20260531, 20260630],
};
if (!projection || !directory || !windows[basename(projection)]) {
  throw Error('Usage: node scripts/data/verify-uscrn.mjs <regional projection.csv> <directory of original daily01 station-year files>');
}
const roster = new Map([
  ['63856','GA_Brunswick_23_S'], ['63829','GA_Newton_11_SW'], ['63828','GA_Newton_8_W'],
  ['53878','NC_Asheville_13_S'], ['63826','SC_Blackville_3_W'], ['03728','SC_McClellanville_7_NE'],
  ['03758','NC_Durham_11_W'], ['63850','GA_Watkinsville_5_SSE'],
]);
const name = basename(projection);
const [first,last] = windows[name];
const dates = [];
for (let date = new Date(`${String(first).slice(0,4)}-${String(first).slice(4,6)}-${String(first).slice(6,8)}T00:00:00Z`);;) {
  const key = date.toISOString().slice(0,10).replaceAll('-','');
  if (+key > last) break;
  dates.push(key);
  date.setUTCDate(date.getUTCDate() + 1);
}
const local = await readFile(projection, 'utf8');
const [header,...lines] = local.trimEnd().split(/\r?\n/);
const profile = name === 'uscrn-profile-june-2025.csv';
const temperature = name.startsWith('uscrn-temperature');
const registered = ['uscrn-regional-july-2026.csv', 'uscrn-regional-aug-oct-2026.csv'].includes(name);
const fields = registered ? [0,1,3,4,9,18] : temperature ? [0,1,4,5,6] : profile ? [0,1,10,19,20] : [0,1,9,18];
const expectedHeader = registered ? 'wban,date_local,longitude_deg,latitude_deg,rain_mm,vwc_5cm' : temperature ? 'wban,date_local,latitude_deg,tmax_c,tmin_c' : profile ? 'wban,date_local,solar_mj_m2,vwc_10cm,vwc_20cm' : 'wban,date_local,rain_mm,vwc_5cm';
if (header !== expectedHeader) throw Error('Unexpected projection header');
const included = new Map();
for (const line of lines) {
  const key = line.split(',',1)[0];
  if (!roster.has(key)) throw Error('Unknown station '+key);
  if (!included.has(key)) included.set(key,[]);
  included.get(key).push(line);
}
for (const [wban,station] of roster) {
  const prior = wban === '03758' || wban === '63850';
  if (name === 'uscrn-regional-june-2023.csv' && prior || name === 'uscrn-transfer-june-2023.csv' && !prior) {
    if (included.has(wban)) throw Error('Station outside projection roster: '+station);
    continue;
  }
  if (!included.has(wban)) throw Error('Missing station '+station);
  const year = Math.floor(first / 10000);
  const src = await readFile(join(directory,`CRND0103-${year}-${station}.txt`),'utf8');
  const rows = src.trim().split(/\r?\n/).map(s => s.trim().split(/\s+/))
    .filter(f => f[0] === wban && +f[1] >= first && +f[1] <= last)
    .map(f => fields.map(i => f[i]).join(','));
  if (rows.join('\n') !== included.get(wban).join('\n')) throw Error('Source projection differs at '+station);
  if (rows.length !== dates.length || rows.some((row,i) => row.split(',')[1] !== dates[i])) {
    throw Error('Incomplete or out-of-order station calendar at '+station);
  }
  console.log(station, rows.length, 'matching rows');
}
console.log('Projection SHA-256',createHash('sha256').update(local).digest('hex'));

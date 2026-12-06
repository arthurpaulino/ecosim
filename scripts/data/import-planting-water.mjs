// node scripts/data/import-planting-water.mjs wetness.json fluxes.json > data/observations/dois-water.csv
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';

const inputs = process.argv.slice(2).map(path => JSON.parse(readFileSync(path, 'utf8')));
assert.equal(inputs.length, 2);
const fields = ['GWETROOT', 'GWETTOP', 'EVPTRNS', 'EVLAND'];
const units = ['1', '1', 'MJ/m^2/day', 'mm/day'];
const series = fields.map((key, i) => {
  const {header, parameters, geometry, properties} = inputs[Math.floor(i/2)];
  assert.deepEqual(header.sources, ['MERRA2']);
  assert.equal(header.time_standard, 'LST');
  assert.deepEqual(geometry.coordinates.slice(0, 2), [-53.102, -25.694]);
  assert.equal(parameters[key].units, units[i]);
  assert.equal(Object.keys(properties.parameter[key]).length, 1278);
  return properties.parameter[key];
});
const lines = ['date,root_wetness,surface_wetness,transpiration_mj_m2,land_evaporation_mm'];
for (let t = Date.UTC(2010, 11, 1); t < Date.UTC(2014, 5, 1); t += 86400000) {
  const date = new Date(t).toISOString().slice(0, 10);
  const values = series.map(s => s[date.replaceAll('-', '')]);
  assert.ok(values.every((v, i) => Number.isFinite(v) && v >= 0 && (i >= 2 || v <= 1)), date);
  lines.push([date, ...values].join(','));
}
console.log(lines.join('\n'));

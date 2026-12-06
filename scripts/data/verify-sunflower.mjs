// Check the bundled observations against the authors' original numeric columns.
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';

const [training, holdout] = process.argv.slice(2);
if (!training || process.argv.length > 4)
  throw Error('Usage: node scripts/data/verify-sunflower.mjs A_Ci_Q_data_1.csv [AQcurve.csv]');
const bundled = name => readFileSync(new URL('../data/observations/' + name, import.meta.url), 'utf8');
const light = ['obs', 'Qin', 'A', 'CO2_s', 'Tleaf', 'VPDleaf'];
const flux = ['obs', 'Qin', 'CO2_s', 'VPDleaf', 'E'];
const water = ['acquisition,obs,ppfd,co2_s,leaf_vpd_kpa,e_mol_m2_s,stable_items,tracked_items,area_cm2'];
for (const [source, acquisition, file] of [
  [training, 'sunflower', 'sunflower-gas-exchange.csv'],
  [holdout, 'aq20191110', 'aqcurve-20191110.csv'],
]) {
  if (!source) continue;
  const lines = readFileSync(source, 'utf8').trimEnd().split(/\r?\n/);
  const header = lines.shift().split(',');
  const indices = names => names.map(name => {
    const i = header.indexOf(name);
    if (i < 0 || i !== header.lastIndexOf(name)) throw Error('Missing or duplicate column ' + name);
    return i;
  });
  const lightFields = indices(light);
  const waterFields = indices(acquisition === 'sunflower' ? flux : [...flux,'Stable','Total','S']);
  const lightRows = [light.join(',')];
  for (const [i,line] of lines.entries()) {
    const fields = line.split(',');
    if (fields.length !== header.length) throw Error('Unexpected field count in row ' + (i+1));
    lightRows.push(lightFields.map(j => fields[j]).join(','));
    const values = waterFields.map(j => fields[j]);
    if (+values[2] >= 395 && +values[2] <= 425) {
      if (acquisition === 'sunflower') values.push('','','');
      water.push([acquisition,...values].join(','));
    }
  }
  const projection = lightRows.join('\n') + '\n';
  assert.equal(projection, bundled(file));
  console.log(lines.length, 'light observations verified. Projection SHA-256', createHash('sha256').update(projection).digest('hex'));
}
const expected = bundled('chamber-transpiration.csv').trimEnd().split('\n');
assert.deepEqual(water, holdout ? expected : expected.filter(row => !row.startsWith('aq20191110,')));
console.log(water.length - 1, 'water observations verified.');

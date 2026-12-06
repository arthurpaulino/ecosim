// Rebuild the narrow hourly observation projection from Cheung et al., Zenodo v1.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';

const [directory, year] = process.argv.slice(2);
const checksums = {
    2021: ['2e68265e0d829c1c4e16a2ea64873cee','7ef94f18090cc6ccd66920b7814d287e','8f252e198ddb52029d8b741f2d37d3a4'],
    2022: ['32c0c829c09f22cca8a60f2abeaf62e3','6d978b79887956021e5c7bcaa158228f','de6e76a6b3d935b584fc2aedf6821f4c']
};
assert.ok(directory && Object.hasOwn(checksums, year), 'usage: node scripts/data/burnley-observations.mjs DIRECTORY 2021|2022');
function read(label, digest, variables) {
    const bytes = readFileSync(join(directory, 'Burnley'+year+'-'+label+'_1hour.csv'));
    assert.equal(createHash('md5').update(bytes).digest('hex'), digest);
    const lines = bytes.toString('utf8').trimEnd().split(/\r?\n/);
    const header = lines.shift().replaceAll('"','').split(',');
    const indices = ['Time',...variables].map(key => header.indexOf(key));
    assert.ok(indices.every(i => i >= 0));
    return lines.map(line => {
        const cells = line.split(',');
        return indices.map(i => cells[i]);
    });
}
const [wetHash, dryHash, weatherHash] = checksums[year];
const wet = read('Irrigated',wetHash,['IrrigationAmount_mm','SoilMoistureContent_Percent']);
const dry = read('Unirrigated',dryHash,['SoilMoistureContent_Percent']);
const weather = read('ReferenceClimateStation',weatherHash,[year === '2021' ? 'Rainfall_mm' : 'Rainfall']);
assert.equal(wet.length,dry.length);
assert.equal(wet.length,weather.length);
const output = ['hour_end_local,rain_mm,irrigation_mm,rainfed_pct,irrigated_pct'];
for (const [i,[time,dose,moisture]] of wet.entries()) {
    assert.equal(time,dry[i][0]);
    assert.equal(time,weather[i][0]);
    output.push([time,weather[i][1],dose,dry[i][1],moisture].join(','));
}
process.stdout.write(output.join('\n')+'\n');

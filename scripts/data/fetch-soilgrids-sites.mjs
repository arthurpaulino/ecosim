#!/usr/bin/env node
// Soil water-holding capacity at each flux tower, for `nature physiology-check` (roadmap
// item A2, protocol flux-site-engine-et).
//
//   node scripts/data/fetch-soilgrids-sites.mjs
//
// Source: SoilGrids 2.0 (Poggio et al. 2021, SOIL 7, 217–240, doi:10.5194/soil-7-217-2021,
// CC-BY-4.0), read from the ISRIC REST service at each tower's coordinates. No registration
// is needed. The script reads `data/observations/plumber2/sites.csv` and writes `soils.csv`
// beside it. It touches no flux data.
//
// Water held at field capacity (33 kPa) and at wilting point (1500 kPa) is given per depth
// band as a fraction of the whole soil volume: the mapped fine-earth value reduced by the
// volume of coarse fragments, which hold no available water.
import fs from 'node:fs';
import path from 'node:path';

const dir = path.join(path.dirname(new URL(import.meta.url).pathname), '..', 'data', 'observations', 'plumber2');
const DEPTHS = [[0, 5], [5, 15], [15, 30], [30, 60], [60, 100], [100, 200]];
const PROPERTIES = ['wv0033', 'wv1500', 'cfvo', 'clay', 'sand'];
// Depth bands of the test's soil column (cm): the evaporation layer, the rest of the top
// metre, and the second metre. Deeper soil takes the second metre's value.
const BANDS = [[0, 10], [10, 100], [100, 200]];

async function query(lat, lon) {
  const url = 'https://rest.isric.org/soilgrids/v2.0/properties/query?' +
    [`lon=${lon}`, `lat=${lat}`, ...PROPERTIES.map((p) => `property=${p}`), ...DEPTHS.map(([a, b]) => `depth=${a}-${b}cm`), 'value=mean'].join('&');
  for (let attempt = 0; ; attempt++) {
    try {
      const response = await fetch(url);
      if (!response.ok) throw new Error(`${response.status} ${url}`);
      return await response.json();
    } catch (error) {
      if (attempt === 4) throw error;
      await new Promise((r) => setTimeout(r, 8000 * (attempt + 1)));
    }
  }
}

const band = (values, [top, bottom]) => {
  let sum = 0;
  for (const [i, [a, b]] of DEPTHS.entries()) sum += values[i] * Math.max(0, Math.min(b, bottom) - Math.max(a, top));
  return sum / (bottom - top);
};

const [header, ...sites] = fs.readFileSync(path.join(dir, 'sites.csv'), 'utf8').trim().split('\n');
const columns = header.split(',');
const out = ['site,field_capacity_0_10cm,field_capacity_10_100cm,field_capacity_100_200cm,wilting_point_0_10cm,wilting_point_10_100cm,wilting_point_100_200cm,coarse_fragments_0_100cm,clay_0_100cm,sand_0_100cm'];
for (const line of sites) {
  const row = line.split(',');
  const [site, lat, lon] = [row[0], row[columns.indexOf('latitude_deg')], row[columns.indexOf('longitude_deg')]];
  const layers = Object.fromEntries((await query(lat, lon)).properties.layers.map((l) => {
    const expected = { wv0033: '(10-2 cm³/cm³)*10', wv1500: '(10-2 cm³/cm³)*10', cfvo: 'cm³/dm³', clay: 'g/kg', sand: 'g/kg' }[l.name];
    if (l.unit_measure.mapped_units !== expected || l.unit_measure.d_factor !== 10) throw new Error(`${site}: ${l.name} units ${l.unit_measure.mapped_units}`);
    const values = l.depths.map((d) => d.values.mean);
    if (values.length !== DEPTHS.length || values.some((v) => v == null)) throw new Error(`${site}: ${l.name} has no value here`);
    // Mapped units are thousandths of the volume (water, fragments) or of the mass (texture).
    return [l.name, values.map((v) => v / 1000)];
  }));
  const whole = (name) => DEPTHS.map((_, i) => layers[name][i] * (1 - layers.cfvo[i]));
  const [capacity, wilting] = [whole('wv0033'), whole('wv1500')];
  if (capacity.some((v, i) => v <= wilting[i])) throw new Error(`${site}: no available water`);
  out.push([site, ...BANDS.map((b) => band(capacity, b).toFixed(4)), ...BANDS.map((b) => band(wilting, b).toFixed(4)), band(layers.cfvo, [0, 100]).toFixed(3), band(layers.clay, [0, 100]).toFixed(3), band(layers.sand, [0, 100]).toFixed(3)].join(','));
  console.log(out.at(-1));
}
fs.writeFileSync(path.join(dir, 'soils.csv'), out.join('\n') + '\n');

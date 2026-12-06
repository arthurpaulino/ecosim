// Project PLUMBER2 FR-Pue half-hourly carbon fluxes to local standard days.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';

const [metadata,raw] = process.argv.slice(2).map(p=>readFileSync(p,'utf8'));
const start = Date.UTC(2003,0,1);
const n = 1826*48;
assert.ok(metadata.includes('seconds since 2000-01-01 00:00:00'));
assert.ok(metadata.includes('Measured: 0, Good-quality gapfilling: 1'));
assert.ok(raw.includes('FR-Pue_2000-2014_FLUXNET2015_Flux.nc;'));
const vars = {GPP:'GPP_NT_VUT_REF',GPP_DT:'GPP_DT_VUT_REF',Resp:'RECO_NT_VUT_REF',
  NEE:'NEE_VUT_REF',NEE_qc:'NEE_VUT_REF_QC'};
const data = {};
for (const [name,field] of Object.entries(vars)) {
  const block=metadata.split('\n    '+name+' {')[1].split('}')[0];
  assert.ok(block.includes('String Fluxnet_name "'+field+'"'));
  assert.ok(block.includes('String units "'+(name==='NEE_qc'?'1':'umol/m2/s')+'"'));
  data[name]=[];
}
let rows;
for (const line of raw.split('\n')) {
  const name=line.match(/^(\w+)\[87648\](?:\[1\]\[1\])?$/)?.[1];
  if(name==='time') rows=data.time=[];
  else if(name) rows=data[name];
  else if(rows===data.time && rows && line.trim()) {
    for(const v of line.split(',')) rows.push(Number(v));
  } else if(line.startsWith('[')) {
    const [,i,v]=line.match(/^\[(\d+)\]\[0\], (.+)$/);
    assert.equal(rows.length,Number(i));
    assert.ok(Number.isFinite(+v) && +v>-9000);
    rows.push(Number(v));
  }
}
for(const field of ['time',...Object.keys(vars)]) assert.equal(data[field].length,n);
for(let i=0;i<n;i++) {
  assert.equal(data.time[i],(start-Date.UTC(2000,0,1))/1000+i*1800);
  assert.ok([0,1,2,3].includes(data.NEE_qc[i]));
}
const out=['date,gpp_nt,gpp_dt,ecosystem_respiration,nee,measured_intervals'];
for(let i=0;i<n;i+=48) {
  const date=new Date(start+i*1800000).toISOString().slice(0,10);
  // Preserve signed values. 1800 s per sample, 12 g C per mol, 1e6 µmol per mol.
  const totals=['GPP','GPP_DT','Resp','NEE'].map(k=>
    (data[k].slice(i,i+48).reduce((s,x)=>s+x,0)*1800*12/1e6).toFixed(6));
  out.push([date,...totals,data.NEE_qc.slice(i,i+48).filter(x=>x===0).length].join(','));
}
console.log(out.join('\n'));

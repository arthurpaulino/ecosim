// PLUMBER2 v1.0, CC BY 4.0. Optional argument is a directory of saved NCI responses.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';

const base='https://thredds.nci.org.au/thredds/dodsC/ks32/CLEX_Data/PLUMBER2/v1-0/Flux/';
const csv=['site,date,gpp_nt,gpp_dt,measured_intervals'];
for(const [site,first,year] of [['GF-Guy',2004,2014],['BR-Sa3',2001,2003],['US-Ton',2001,2014]]){
  const file=site+'_'+first+'-'+year+'_FLUXNET2015_Flux.nc';
  async function get(ext,query){
    if(process.argv[2]) return readFileSync(join(process.argv[2],site+ext),'utf8');
    const response=await fetch(base+file+query);
    assert.ok(response.ok,response.statusText);
    return response.text();
  }
  const start=Date.UTC(year,0,1);
  const offset=(start-Date.UTC(first,0,1))/1800000;
  const range='['+offset+':1:'+(offset+17519)+']';
  const fields={GPP:'GPP_NT_VUT_REF',GPP_DT:'GPP_DT_VUT_REF',NEE_qc:'NEE_VUT_REF_QC'};
  const meta=await get('.das','.das');
  assert.ok(meta.includes('seconds since '+first+'-01-01 00:00:00'));
  assert.ok(meta.includes('Measured: 0, Good-quality gapfilling: 1'));
  for(const [key,id] of Object.entries(fields)){
    const block=meta.split('\n    '+key+' {')[1].split('}')[0];
    assert.ok(block.includes('"'+id+'"') && block.includes('String units "'+(key==='NEE_qc'?'1':'umol/m2/s')+'"'));
  }
  const grids=Object.keys(fields).map(k=>k+'.'+k+range+'[0][0]');
  const raw=await get('.txt','.ascii?time'+range+','+grids.join(','));
  assert.ok(raw.includes(file+';'));
  const data={};
  let key;
  for(const line of raw.split(/-{20,}\n/)[1].split('\n')){
    if(!line.trim()) continue;
    const header=line.match(/^(\w+)\[17520\](?:\[1\]\[1\])?$/);
    if(header){
      key=header[1];
      data[key]=[];
    }else if(key==='time'){
      for(const t of line.split(',')) data.time.push(+t);
    }else{
      const [,i,value]=line.match(/^\[(\d+)\]\[0\], (.+)$/);
      assert.equal(+i,data[key].length);
      assert.ok(Number.isFinite(+value) && +value>-9000);
      data[key].push(+value);
    }
  }
  for(const k of ['time',...Object.keys(fields)]) assert.equal(data[k].length,17520);
  for(let i=0;i<17520;i++){
    assert.equal(data.time[i],(offset+i)*1800);
    assert.ok([0,1,2,3].includes(data.NEE_qc[i]));
  }
  for(let i=0;i<17520;i+=48){
    const date=new Date(start+i*1800000).toISOString().slice(0,10);
    const gpp=['GPP','GPP_DT'].map(k=>(data[k].slice(i,i+48).reduce((a,b)=>a+b,0)*1800*12/1e6).toFixed(6));
    csv.push([site,date,...gpp,data.NEE_qc.slice(i,i+48).filter(v=>v===0).length].join(','));
  }
}
console.log(csv.join('\n'));

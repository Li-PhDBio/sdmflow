import {api,post,query,runPath,saveBlob} from './api.js';
import {chooseFiles} from './files.js';
import {checkAdvanced,runOptions} from './advanced.js';
import {maxentIssue} from './maxent_tuning.js';
import {glmIssue,checkMaxnet,responses,cvNames} from './forms.js';
import {$,html,paint,dialog,tabular,message,nameOf,shortId,stateText,fmt} from './ui.js';

const CAP=16;
export async function batchSpecies(state,refresh) {
  const p=JSON.parse(JSON.stringify(runOptions(state.project,'train')));
  if (!p.models.length || !(p.layers.length || p.table_columns.length)) throw new Error('请先配置预测变量并选择算法。');
  if (p.selection_dataset==='evaluation') throw new Error('批量训练不共享独立评估表。请改用其他成员筛选依据或分别提交。');
  const issue=glmIssue(p)||maxentIssue(p,state.boot);
  if (issue) throw new Error(issue);
  checkMaxnet(p);
  checkAdvanced(p,'train');
  const files=await chooseFiles({title:'选择物种记录表 · 每个物种一份 CSV',type:'csv',multiple:true,limit:state.boot.upload_limit});
  if (!files) return;
  const jobs=files.map((path,i)=>({
    path, name:Array.from((i+1)+' · '+nameOf(path).replace(/\.csv$/i,'')+' · '+state.name).slice(0,80).join(''),
    status:i<CAP?'待提交':'未提交 · 超过本批 16 项上限'
  }));
  const count=Math.min(CAP,jobs.length);
  const d=dialog('确认多物种训练清单',html`
    <p>每个 CSV 应只含一个物种。共用当前工程的环境、抽样、验证、模型、集合、情景和研究信息。请逐一确认这些设置适用于所选物种。</p>
    <small>${responses[p.response]} · ${cvNames[p.cv]||p.cv} · 种子 ${p.seed} · ${p.models.join('、')} · ${p.ensemble}</small>
    <small>${p.table_columns.length?'共用变量列 '+p.table_columns.join('、'):'共用图层 '+p.layers.map(nameOf).join('、')}</small>
    ${message('仅使用清单内的观测表，不附带草稿的独立评估表。每项单独创建训练任务，原草稿和旧结果保持不变。',p.evaluation?'warn':'info')}
    <b id="batch-summary" role="status">已选 ${jobs.length} 项，本次最多提交 ${count} 项。${jobs.length>count?'超出部分请另行提交。':''}</b>
    ${tabular(['训练名称','记录表路径','提交状态 / 运行编号'],jobs.map((job,i)=>[
      job.name,job.path,html`<span id="batch-item-${i}">${job.status}</span>`]))}
    <small>任务受理后请在任务历史中核对实际运行结果。停止提交不会取消已经受理的任务。</small>`,'提交 '+count+' 项',true);
  const submit=$('[type=submit]',d), dismiss=$('footer [data-dismiss]',d), summary=$('#batch-summary',d);
  submit.id='batch-submit';
  let busy=false, stop=false, finished=false;
  function close() {
    if (!busy) return d.close();
    stop=true;
    summary.textContent='正在等待当前请求返回，不再继续提交。';
  }
  d.querySelectorAll('[data-dismiss]').forEach(el=>el.onclick=close);
  d.oncancel=e=>{ if (busy) {e.preventDefault();close();} };
  $('form',d).onsubmit=async e=>{
    e.preventDefault();
    if (busy || finished) return;
    busy=true;
    submit.disabled=true;
    dismiss.textContent='停止提交';
    const ids=new Set();
    let unknown=0;
    for (let i=0; i<count && d.open; i++) {
      const job=jobs[i], cell=$('#batch-item-'+i,d);
      if (stop) {cell.textContent='未提交 · 本批已停止';continue;}
      cell.textContent='正在提交…';
      try {
        const r=await post('runs',{kind:'train',name:job.name,project:{...p,observations:job.path,evaluation:null}});
        if (!r?.id || ids.has(r.id)) throw new Error('运行编号缺失或重复，请核对历史。');
        ids.add(r.id);
        cell.title=r.id;
        cell.dataset.run=r.id;
        cell.textContent='已受理 · '+shortId(r.id)+' · '+(stateText[r.status]||'请查历史');
      } catch (error) {
        const rejected=error.status>=400 && error.status<500;
        if (!rejected) unknown++;
        cell.textContent=(rejected?'未提交 · ':'未确认，请先核对历史 · ')+error.message;
        stop=stop || !rejected || [401,403,409,429].includes(error.status);
      }
    }
    busy=false;
    finished=true;
    dismiss.textContent='关闭';
    submit.hidden=true;
    summary.textContent=`已受理 ${ids.size} 项，未提交 ${jobs.length-ids.size-unknown} 项，待确认 ${unknown} 项。`;
    refresh();
  };
}

export const zoneKinds=['Binary','Change','OrdinalChange','NumericChange'];
function csvCell(value) {
  let text=String(value ?? '');
  if (typeof value==='string' && /^\s*[=+@-]/.test(text) && !Number.isFinite(Number(text))) text="'"+text;
  return '"'+text.replaceAll('"','""')+'"';
}
export async function regionStats(id,layer,limit) {
  if (!zoneKinds.includes(layer?.kind)) return;
  const files=await chooseFiles({title:'选择同网格 EPSG:4326 整数区划栅格',type:'raster',limit});
  if (!files) return;
  const zones=files[0];
  const d=dialog('分区统计',html`
    <p>${layer.name}</p><small>区划图层 · ${zones}</small>
    <div class="stack" id="regions-result" aria-live="polite">正在按完整图层的共同有效像元统计…</div>`,'导出 CSV',true);
  const submit=$('[type=submit]',d), target=$('#regions-result',d);
  const controller=new AbortController();
  d.onclose=()=>controller.abort();
  $('footer [data-dismiss]',d).textContent='关闭';
  submit.id='regions-export';
  submit.disabled=true;
  try {
    const url=runPath(id,'/regions?'+query({layer:layer.index,zones}));
    const data=await api(url,{signal:controller.signal});
    if (!d.open) return;
    const {columns,rows,common_cells,area_km2,basis}=data;
    if (!Array.isArray(columns)||!Array.isArray(rows)) throw new Error('未取得完整分区表。');
    const unit={Binary:'二值适生区',Change:'二元范围变化',OrdinalChange:'有序等级变化',NumericChange:'数值升降'}[layer.kind];
    paint(target,html`
      <b>共同有效像元 ${fmt(common_cells)} 个　·　近似面积 ${fmt(area_km2)} km²</b>
      <small>${unit} · ${basis}。按区划与结果图层重叠的有效区域统计，缩放和平移不改变统计范围。空值不代表零。</small>
      ${rows.length?tabular(columns,rows):message('没有可汇总的分区。请检查覆盖范围和 NoData。','warn')}`);
    submit.disabled=!rows.length;
    $('form',d).onsubmit=e=>{
      e.preventDefault();
      if (submit.disabled) return;
      const lines=[columns,...rows].map(row=>row.map(csvCell).join(',')+'\r\n');
      saveBlob('Sdmflow-'+id+'-layer-'+layer.index+'-regions.csv',['\uFEFF',...lines],'text/csv;charset=utf-8');
    };
  } catch(error) {
    if (d.open) paint(target,message((error.code?error.code+' · ':'')+error.message,'bad'));
  }
}

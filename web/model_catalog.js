import {$,html,paint,dialog,icon,message,tabular,entries,list,fmt,nameOf,option} from './ui.js';
import {api,download,runPath,query} from './api.js';

const labels={single:'单模型',ensemble:'集合模型',enmeval:'ENMeval'};
const foldLabel=n=>n===0?'全量':Number.isInteger(n)?'第 '+n+' 折':'—';
const limit=50;

export function modelCatalog(kind) {
  if (!['train','assemble','enmeval'].includes(kind)) return '';
  return html`<details class="panel extra" id="model-catalog">
    <summary>已拟合模型 · 筛选与下载</summary>
    <div class="stack">
      <small>按归档核对模型身份和实际设置。下载会保留整个模型文件，同一文件可能包含多个模型。</small>
      <form id="model-query" class="stack">
        <div class="fields">
          <label>模型类型<select name="kind" id="model-kind"><option value="">全部类型</option>
            ${entries(labels).filter(([v])=>kind==='enmeval'?v==='enmeval':v!=='enmeval')
              .map(([v,k])=>option(v,k,''))}</select></label>
          <label>算法<input name="algo" id="model-algo" maxlength="64" placeholder="${kind==='enmeval'?'如 maxnet':'如 GLM'}"></label>
          ${kind!=='enmeval' && html`<label>筛选依据<input name="filtered_by" id="model-filtered-by" maxlength="64" placeholder="如 AUCroc"></label>
           ${[['pa','背景组 PA'],['cv','验证重复 CV'],['fold','折号']].map(([key,name])=>html`<label>${name}
              <input name="${key}" id="model-${key}" maxlength="10" inputmode="numeric" placeholder="${key==='fold'?'0 表示全量':'从 1 起'}"></label>`)}`}
        </div><div class="row">
          <button class="utility" type="submit" id="model-filter">筛选模型</button>
          <button class="link" type="reset">清除筛选</button>
        </div>
      </form>
      <div id="model-list" class="stack"></div>
    </div>
  </details>`;
}

const precision=v=>Number.isFinite(v)?Number(v.toPrecision(6)):'—';
function formula(selection) {
  const g=selection;
  if (!g?.formula) return '';
  return html`<b class="formula">${g.formula}</b>
    <small>训练记录 ${fmt(g.n_train)} · ${g.selected_type} · 交互项级别 ${g.interaction_level} · ${g.criterion} ${precision(g.final_criterion)} · k = ${precision(g.k)}</small>
    ${list(g.steps).length>0 && tabular(['逐步变化','秩','离差',g.criterion],
      g.steps.map(v=>[v.change,v.rank,precision(v.deviance),precision(v.criterion)]))}
    ${list(g.candidates).length>0 && html`<details class="extra"><summary>候选公式与训练分数</summary>
      ${tabular(['类型','交互项级别',g.metric_eval,'异常'],g.candidates.map(c=>
        [c.formula_type,c.interaction_level,precision(c.score),c.error || '—']))}</details>`}
    ${list(g.warnings).map(v=>message(v,'warn'))}`;
}

export function glmSelection(metrics,validationOnly) {
  const glm=metrics?.GLM;
  const items=list(glm?.folds).map((r,i)=>[foldLabel(r.fold??i+1),r.glm_selection]);
  if (!validationOnly && glm?.glm_selection) items.unshift(['全量',glm.glm_selection]);
  const rows=items.filter(([,record])=>record?.formula);
  if (!rows.length) return '';
  return html`<details class="panel extra" id="glm-selection"><summary>GLM 公式与逐步选择 · ${rows.length} 项拟合</summary>
    <div class="stack"><small>各模型在自己的训练记录上选择公式。候选分数不可替代折外评价。</small>
    <label>查看拟合<select id="glm-fit">${rows.map(([name],i)=>option(i,name,0))}</select></label>
    <div class="stack" id="glm-steps">${formula(rows[0][1])}</div></div></details>`;
}
export function bindGlmSelection(metrics,validationOnly) {
  const control=$('#glm-fit');
  if (!control) return;
  const g=metrics.GLM,rows=list(g.folds).map(r=>r.glm_selection).filter(row=>row?.formula);
  if (!validationOnly && g.glm_selection?.formula) rows.unshift(g.glm_selection);
  control.onchange=()=>paint('#glm-steps',formula(rows[control.selectedIndex]));
}

async function details(id,item,files) {
  const modal=dialog('模型 · '+item.id,html`<div role="status">正在读取模型信息…</div>`,'关闭',true);
  $('footer [data-dismiss]',modal).hidden=true;
  const body=$('.dialog-body',modal),abort=new AbortController();
  modal.onclose=()=>abort.abort();
  try {
    const data=await api(runPath(id,'/models?'+query({id:item.id})),{signal:abort.signal});
    if (!modal.open) return;
    const hit=list(data.items).find(v=>v.id===item.id);
    if (!hit) throw new Error('归档中未找到该模型。');
    const info=data.detail ?? hit.detail;
    const artifacts=[['download',hit.file,'下载模型文件']];
    if (hit.kind==='enmeval') artifacts.push(['lambdas','models/'+hit.id+'.lambdas','原始系数'],
      ['features','models/'+hit.id+'.features.json','解析特征']);
    const links=artifacts.filter(([key,path])=>path && (key==='download'||files.some(f=>f.path===path)));
    const fields=[['类型',labels[hit.kind]],['算法',hit.algorithm],['集合组',hit.group],['候选排名',hit.rank],
      ['筛选阈值',hit.threshold],['背景组',hit.pa],['验证重复',hit.cv],
      ['拟合范围',foldLabel(hit.fold)],['筛选依据',hit.filtered_by],['成员数',hit.member_count],
      ['模型文件',hit.file],['文件内序号（从 0 起）',hit.position],['SHA-256',hit.sha256]];
    paint(body,html`<div class="stack" id="model-detail">
      <b>${hit.id}</b><dl class="properties">${fields.filter(([,v])=>v!=null).map(([k,v])=>html`<div>
        <dt>${k}</dt><dd>${v}</dd></div>`)}</dl>
      ${hit.kind==='single' && hit.fold===0 && message('全量拟合可共享模型文件。请按从 0 起的序号定位，下载会保留整个文件。')}
      ${hit.kind==='enmeval' && info && html`<small>${info.fc?'FC '+info.fc+' · RM '+info.rm:'尾部 '+list(info.tails).join('、')}
        · AICc ${precision(info.aicc)} · 验证 AUC ${precision(info.auc_val?.avg)}</small>`}
      ${formula(info?.glm_selection)}
      ${info!=null && html`<details class="extra"><summary>实际设置与评价记录</summary>
        <pre tabindex="0">${JSON.stringify(info,null,2)}</pre></details>`}
      <div class="row">${links.map(([key,,label])=>html`<button type="button" id="model-${key}" class="utility">${icon('download')} ${label}</button>`)}</div>
    </div>`);
    for (const [key,path] of links) {
      const button=$('#model-'+key,modal);
      button.onclick=async()=>{
        button.disabled=true;
        try {await download(runPath(id,'/file?'+query({path})),nameOf(path),files.find(f=>f.path===path)?.size);}
        catch(e) {$('.inline-error',modal).textContent=e.message;}
        finally {button.disabled=false;}
      };
    }
  } catch(e) {if (modal.open) paint(body,message(e.message,'bad'));}
}

export function mountCatalog(id,files) {
  const panel=$('#model-catalog');
  if (!panel) return;
  const form=$('#model-query',panel),body=$('#model-list',panel);
  let pending,loaded=false,filters={};
  async function page(offset) {
    pending?.abort();
    const controller=new AbortController();
    pending=controller;
    paint(body,message('正在读取模型清单…'));
    try {
      const result=await api(runPath(id,'/models?'+query({...filters,offset,limit})),{signal:controller.signal});
      if (controller.signal.aborted || !panel.isConnected) return;
      const items=list(result.items),total=result.total;
      loaded=true;
      if (!items.length) return paint(body,message(total?'此页没有可用条目。':'没有符合条件的模型。'));
      const end=offset+items.length;
      paint(body,html`<div class="row split">
        <small aria-live="polite">显示 ${fmt(offset+1)}–${fmt(end)} 项，共 ${fmt(total)} 项。点击模型编号查看详情与下载。</small>
        ${total>items.length && html`<div class="row">
          <button id="models-prev" type="button" class="utility" ${offset===0&&'disabled'}>上一页</button>
          <button id="models-next" type="button" class="utility" ${end>=total&&'disabled'}>下一页</button></div>`}</div>
        ${tabular(['模型编号','类型','算法','背景组','验证重复','拟合范围','筛选依据','成员数'],
          items.map((v,i)=>[html`<button type="button" class="link" data-model-index="${i}">${v.id}</button>`,
            labels[v.kind]||v.kind,v.algorithm,v.pa,v.cv,foldLabel(v.fold),v.filtered_by,v.member_count]))}`);
      body.onclick=event=>{
        const button=event.target.closest('button');
        if (!button) return;
        if (button.dataset.modelIndex!=null) return details(id,items[Number(button.dataset.modelIndex)],files);
        if (button.id==='models-prev') page(Math.max(0,offset-limit));
        if (button.id==='models-next') page(end);
      };
    } catch(e) {if (!controller.signal.aborted) paint(body,message(e.message,'bad'));}
  }
  panel.ontoggle=()=>{
    if (panel.open && !loaded) page(0);
    if (!panel.open && !loaded) pending?.abort();
  };
  const kind=$('#model-kind',form);
  kind.onchange=()=>{
    for (const key of ['pa','cv','fold']) {
      const field=form.elements.namedItem(key);
      if (field) field.disabled=kind.value==='ensemble';
    }
    const by=form.elements.namedItem('filtered_by');
    if (by) by.disabled=kind.value==='single';
  };
  form.onsubmit=e=>{
    e.preventDefault();
    const next={};
    for (const [key,raw] of new FormData(form)) {
      const value=raw.trim();
      if (!value) continue;
      if (['pa','cv','fold'].includes(key) && (!/^\d+$/.test(value) || key!=='fold' && Number(value)<1)) {
        pending?.abort();
        form.elements.namedItem(key).focus();
        return paint(body,message('背景组、验证重复从 1 起，折号从 0 起，请填整数。','warn'));
      }
      next[key]=value;
    }
    filters=next;
    page(0);
  };
  form.onreset=()=>{filters={};queueMicrotask(()=>kind.onchange());page(0);};
  return ()=>pending?.abort();
}

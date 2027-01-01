import {html, icon, list, entries, fmt, shortId, message, active, kindText, stateText} from './ui.js';
import {cvNames, responses, dataForm, samplingForm, modelsForm, projectionForm} from './forms.js';
import {workflow} from './workflow.js';
import {biomodForm} from './biomod.js';
import {enmForm} from './enmeval.js';
import {projectRows, runRows, resultHeader, summaryMarkup} from './results.js';

const titles = {biomod:'biomod2 工具',enmeval:'ENMeval',home:'首页',workflow:'工作流',projects:'工程库',data:'工程数据',sampling:'采样与分折',models:'模型与集合',projection:'情景投影',results:'结果与地图',history:'任务历史'};
export const steps = ['data','sampling','models','projection'];
export function navigation(page) {
  const item = key => html`<button data-page="${key}" aria-current="${page===key?'page':'false'}">
    ${icon(key==='workflow'?'models':key)}<span>${titles[key]}</span></button>`;
  return html`<div>${item('home')}${item('workflow')}${item('projects')}</div><small>建模流程</small>
    <div>${steps.map(item)}${item('results')}</div><small>独立分析</small><div>${item('biomod')}${item('enmeval')}</div><small>服务器</small><div>${item('history')}</div>`;
}
function home(s) {
  return html`<div class="page-head"><div><p class="eyebrow">物种分布建模</p><h1>研究工作台</h1></div>
    <div class="row"><button class="link" data-page="workflow">查看工作流</button>
      <button class="primary" id="new" data-act="new">${icon('plus')} 新建工程</button></div></div>
    <div class="home-grid">
      <section class="welcome panel">
        <div class="hero-mark" aria-hidden="true">${icon('data')}</div>
        <h2>从观测记录开始</h2>
        <p>选择服务器文件或上传 CSV 和环境图层，核对发生点与分折。</p>
        <div class="row"><button class="link" data-act="import">选择记录表 ${icon('arrow')}</button>
          <button class="link" data-page="projects">打开工程</button></div>
      </section>
      <section class="example panel">
        <svg class="forest" viewBox="0 0 210 190" aria-hidden="true">
          <path fill="#cee5f9" d="M0 160 91 53l21 19 31-33 67 74v77H0z"/>
          <path fill="#adcfef" d="m0 179 86-67 36 15 88-74v137H0z"/>
          <path fill="#76aad9" d="M10 190c53-24 96-43 132-46s54-17 68-26v72z"/>
          <path fill="#155f9f" d="M146 34 128 82l8-3-21 43 13-5-23 44 38-9v22h7v-22l36 9-23-44 13 5-21-43 9 3z"/>
          <path fill="#4389c1" d="m87 98-13 31 7-2-16 30 10-4-13 24 24-4v12h5v-12l22 4-13-24 9 4-15-30 7 2zM189 95l-9 26 5-3-10 25 6-4-14 27 19-4v14h5v-14l16 4-11-27 6 4-10-25 6 3z"/>
        </svg>
        <p class="eyebrow">内置教学工程</p><h2>欧洲冷杉</h2><p><i>Abies alba</i> · 上奥地利州</p>
        <small>CHELSA 2.1　·　GLM 与 SRE</small>
        <div><button id="example" class="utility" data-act="example">打开示例 ${icon('next')}</button></div>
      </section>
    </div>
    <div class="home-grid recent">
      <section class="panel"><div class="row split"><h2>最近工程</h2><button class="link" data-page="projects">全部</button></div>
        ${projectRows(s.projects.slice(0,4))}</section>
      <section class="panel"><div class="row split"><h2>任务动态</h2><button class="link" data-page="history">全部</button></div>
        ${runRows(s.runs.slice(0,4))}</section>
    </div>`;
}
export function inspector(s) {
  const p=s.project;
  const archive=s.page==='projection' && !!s.source;
  const stacks=entries(p.prediction_stacks).length;
  const jump=s.page==='sampling'?['prepare','去核查']:
    s.page==='models'?(s.validateOnly?['validate','去验证']:['train','去训练']):
    s.page==='projection'?(archive?['project','去投影']:!s.validateOnly?['train','去建模并投影']:null):null;
  const col=list(s.preview?.headers).findIndex(k=>['species','scientificname','物种'].includes(k.trim().toLowerCase()));
  const species=Array.from(new Set(list(s.preview?.rows).map(r=>r[col]).filter(Boolean)));
  const rows=archive && s.sourceEnm ? [
    ['模型来源','ENMeval'],['可用模型',s.members?fmt(s.members.length):'读取中'],
    ['选择模型',p.projection_members.length || '全部'],['新环境文件',p.layers.length],['附加情景',entries(p.scenarios).length],
    ['计算方式','只做预测']
  ] : archive ? [
    ['归档响应',responses[s.sourceResponse] || '读取中'],
    ['可用成员',s.members?fmt(s.members.length):'读取中'],
    ['选定成员',p.projection_members.length || '自动选择'],
    ['输入来源',stacks?'成员预测栈':'环境变量'],
    [stacks?'预测栈':'其他情景',stacks || entries(p.scenarios).length],
    ['变化配对',p.range_pairs.length || '按默认规则']
  ] : [
    ['响应类型',responses[p.response]],
    ['观测记录表',p.observations?'已选择':'未选择'],
    species.length>0 && ['预览物种',species.length===1?species[0]:'多种，需核对'],
    [s.table?'预测变量列':'环境图层',fmt(s.table?p.table_columns.length:p.layers.length)],
    ['验证策略',cvNames[p.cv] || p.cv],['算法',p.models.join('、') || '未选择'],
    !s.validateOnly && ['集合方法',p.ensemble],['环境情景',entries(p.scenarios).length]
  ].filter(Boolean);
  return html`<section class="panel stack"><h2>工程摘要</h2>
    <dl class="properties">${rows.map(([key,value])=>html`<div><dt>${key}</dt><dd>${value}</dd></div>`)}</dl>
    ${s.validateOnly && !archive && html`<small>运行方式 · 仅交叉验证</small>`}
    ${archive && html`<small title="${s.source}">归档来源 · ${shortId(s.source)}</small>`}
    ${!archive && s.checked===true && message('当前配置已通过分折核查。','good')}
    ${!archive && s.checked===false && message('分折存在问题，请修改后重新核查。','warn')}
    <div class="row split"><button class="link" data-page="workflow">返回工作流</button><button class="link" data-act="raw">查看或编辑完整配置</button>
      ${jump && html`<a class="link jump" href="#${jump[0]}" data-jump="${jump[0]}">${jump[1]} ${icon('next')}</a>`}</div>
    ${s.page==='data' && html`<button class="utility" data-act="prepare" id="prepare">仅核查并导出分折</button>`}
    ${s.page==='sampling' && !s.validateOnly && html`<button class="utility" data-act="train" id="train" ${s.checked===false && 'disabled'}>开始建模</button>`}
  </section>`;
}
export function progress(s) {
  const run=s.runs.find(r=>active(r) && r.id===s.current) || s.runs.find(active);
  if (!run) return '';
  return html`<div class="running"><span class="spinner"></span><div>
    <b>${stateText[run.status]} · ${run.name} · ${kindText[run.kind]}</b>
    <small>${run.status==='cancelling'?'等待后台停止，本轮拟合可能仍在运行。':run.message}</small></div>
    <button class="link" data-page="history">查看任务</button>
    <button id="cancel" class="link danger" data-act="cancel" data-id="${run.id}" ${run.status==='cancelling' && 'disabled'}>取消</button></div>`;
}
export function pageView(s) {
  const page=s.page;
  const header=html`<div class="page-head"><h1>${titles[page]}</h1>
    <div class="row">${page==='projects' && html`<button class="link" id="compare" data-act="compare">比较训练记录</button><button class="utility" data-act="new">新建工程</button>`}
      ${['history','projects','results'].includes(page) && html`<button class="utility" data-act="refresh">${icon('refresh')} 刷新</button>`}
      ${page==='data' && html`<button class="link" id="example" data-act="example">打开示例</button>`}
    </div></div>`;
  if (page==='home') return home(s);
  if (page==='biomod') return html`${header}${biomodForm(s)}`;
  if (page==='enmeval') return html`${header}${enmForm(s)}`;
  if (page==='workflow') return html`${header}${workflow(s)}`;
  if (steps.includes(page)) {
    const i=steps.indexOf(page),view={data:dataForm,sampling:samplingForm,models:modelsForm,projection:projectionForm}[page];
    return html`${header}<div class="work-grid">
      <div class="stack">${view(s)}
        <div class="row split stepper"><button class="link" data-page="${steps[i-1] || 'home'}">返回${titles[steps[i-1] || 'home']}</button>
        ${i<3 && html`<button class="${i===0?'primary':'utility'}" data-page="${steps[i+1]}">${titles[steps[i+1]]} ${icon('arrow')}</button>`}</div>
      </div>
      <aside id="inspector" aria-label="工程摘要">${inspector(s)}</aside></div>`;
  }
  if (page==='history' || page==='projects') return html`${header}<div class="panel stack">
    <input type="search" id="find-list" placeholder="按名称或编号搜索" aria-label="搜索">
    <div id="list">${page==='history'?runRows(s.runs):projectRows(s.projects)}</div></div>`;
  const r=s.runs.find(v=>v.id===s.current);
  if (!r) return html`${header}<section class="panel stack"><h2>选择一次运行</h2>${runRows(s.runs)}</section>`;
  return html`${header}<div class="stack">
    <div><button class="link" data-act="all-results">查看全部运行</button></div>
    ${resultHeader(r)}${r.status==='completed' && (s.summary ? summaryMarkup(r,s.summary) :
      message(s.resultError || '正在读取结果…',s.resultError?'bad':'info'))}</div>`;
}

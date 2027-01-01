import {api,post,session,query,segment,runPath,download} from './api.js';
import {connectionFields,bindConnection} from './connection.js';
import {viewLambdas,enmRequest,normalizeEnm,updateEnm,refreshPlan} from './enmeval.js';
import {biomodPlan,biomodRequest,biomodAction,updateBiomod} from './biomod.js';
import {editMaxent,maxentIssue} from './maxent_tuning.js';
import {mountCatalog,bindGlmSelection} from './model_catalog.js';
import {mountEnmSummary} from './enmeval_results.js';
import {pointsDialog} from './enmeval_figures.js';
import {$,html,paint,icon,ask,toast,fmt,active,kindText,list,entries,nameOf,shortId} from './ui.js';
import {steps,navigation,pageView,progress,inspector} from './views.js';
import {glmIssue,checkMaxnet,reviewMaxnet,validationConflicts,fileSlots,normalize,changeResponse,updateField,addRule,editGrid,fillSearch,clearSearch,undoClear} from './forms.js';
import {chooseFiles} from './files.js';
import {resultFiles,viewTable,projectRows,runRows} from './results.js';
import {mountMap} from './map.js';
import {compareRuns} from './compare.js';
import {viewPlot} from './charts.js';
import {inspectRaster} from './raster.js';
import {manageCandidates} from './candidates.js';
import {stageArchive,areaArchive} from './workflow.js';
import {batchSpecies} from './extras.js';
import {referencePreset} from './solvers.js';
import {estimateRange,createArea} from './spatial.js';
import {advanced,checkAdvanced,runOptions} from './advanced.js';

let s, timer, disposeMap, disposeEnm, disposeCatalog, historyBusy=false, submitting=false;
let stamp=0, summaryRequest=0, authEpoch=0;
const actionsInFlight=new Set();
const isEditing=()=>s && steps.includes(s.page);
const byTime=values=>list(values).slice().sort((a,b)=>b.created-a.created);
const validDraft=()=>{
  const bad=$('#main input:invalid,#main select:invalid,#main textarea:invalid');
  if (bad) {
    const panel=bad.closest('details');
    if (panel) panel.open=true;
    bad.reportValidity();
    return false;
  }
  return true;
};
function report(error) {
  const target=s ? $('#problem') : $('#auth-error');
  if (!error) { target.replaceChildren(); return; }
  const message=error.code ? error.code+' · '+error.message : error.message || String(error);
  if (!s) { target.textContent=message; return; }
  paint(target,html`<div class="error-box"><span>${message}</span>
    <button aria-label="关闭提示" data-act="clear" class="icon-button">${icon('close')}</button></div>`);
  target.scrollIntoView({block:'nearest'});
}

function header() {
  if (!s) return;
  if (document.activeElement!==$('#project-name')) $('#project-name').value=s.name;
  $('#dirty').textContent=s.dirty?'未保存':s.saved?'已保存':'';
  const viewing=s.page==='results';
  const run=viewing?s.runs.find(r=>r.id===s.current):null;
  $('#draft-identity').hidden=viewing;
  $('#run-identity').hidden=!viewing;
  $('#run-kind').textContent=run?'运行 · '+(kindText[run.kind] || run.kind):'运行记录';
  $('#run-name').textContent=run?.name || '选择一次运行';
  $('#run-number').textContent=run?shortId(run.id):'全部';
  $('#run-identity').title=run?run.name+' · '+run.id:'全部运行记录';
  const back=$('#back-draft');
  back.hidden=!viewing;
  back.dataset.page=s.lastEditor || 'data';
  back.title='返回草稿 · '+s.name+(s.dirty?'（未保存）':'');
  $('#save').hidden=viewing;
  $('#save').disabled=viewing || submitting;
  paint('#connection',html`<span class="dot ${s.online?'online':'offline'}"></span>
    ${s.online?'服务器已连接':'正在重连'}<small>v${s.boot.version}</small>`);
}
function drawInspector() {
  if (s.page==='enmeval') refreshPlan(s,submitting);
  if (s.page==='biomod') biomodPlan(s,submitting);
  if (isEditing() && $('#inspector')) paint('#inspector',inspector(s));
  const tuningIssue=glmIssue(s.project)||maxentIssue(s.project,s.boot);
  if ($('#validate')) {
    const blockers=validationConflicts(s.project);
    if (tuningIssue) blockers.push(tuningIssue);
    if (s.checked===false) blockers.push('当前分折未通过核查。请先修改分折。');

    paint('#validation-issues',blockers.map(t=>html`<p class="notice warn">${t}</p>`));
    $('#validate').disabled=!!blockers.length || submitting;
  }
  const train=$('#train');
  if (train) {
    train.disabled=s.checked===false || submitting || !!tuningIssue;
    train.title=s.checked===false?'请修正分折后重新核查':tuningIssue;
  }
  for (const id of ['prepare','project','assemble']) {
    const node=$('#'+id);
    if (node) node.disabled=submitting || (id==='assemble' && entries(s.project.prediction_stacks).length>0) ||
      (id==='project' && s.source && (!s.members || (s.sourceEnm && (!s.members.length ||
        !s.project.layers.length && !entries(s.project.scenarios).length))));
  }
}
// This only controls draft feedback. The server always checks the actual files again.
function samplingKey(p) {
  return JSON.stringify(['observations','evaluation','na_rm','response','table_columns','layers','mask','template','alignment',
    'cv','cv_group','cv_block_km','cv_buffer_km','cv_column','cv_repetitions','cv_series_length','folds',
    'seed','thin_km','deduplicate','training_fraction','weights','balance','prevalence','categorical','pa_column',
    'pseudo_absence','background','background_sizes','pa_seed','pa_repetitions','min_km','max_km','sre_quantile',
    'calibration_column','aggregation','reference_sampling','factor_priority','priority_masks','screen','env_filter','env_keep','env_seed','bias_layer'].map(key=>p[key]));
}
function change(standalone=false) {
  const signature=JSON.stringify(s.project);
  if (s.lastProject!==signature) {
    const changes=Object.keys(s.editor.stages || {}).filter(kind=>standalone?kind===(standalone===true?'enmeval':standalone):kind!=='biomod' && (kind!=='prepare'||s.lastSampling!==samplingKey(s.project)));
    if (changes.length) s.editor.stale=[...new Set([...list(s.editor.stale),...changes])];
    s.lastProject=signature;
    s.lastSampling=samplingKey(s.project);
  }
  stamp++;
  s.dirty=true;
  for (const undo of ['areaUndo','rangeUndo']) {
    if (s[undo] && entries(s[undo].after).some(([k,v])=>s.project[k]!==v)) s[undo]=null;
  }
  const key=samplingKey(s.project);
  if (s.checkedKey!==key) s.checked=null;
  for (const [id,submitted] of s.preparations) if (submitted!==key) s.preparations.delete(id);
  header();
  drawInspector();
}
function showOutputs() {
  if ($('#outputs')) paint('#outputs',resultFiles(list(s.summary.files),s.fileQuery,s.fileGroup,s.filePage));
}
function placeNavigation() {
  const nav=$('#navigation'),item=$('[aria-current=page]',nav);
  if (!item || nav.scrollWidth<=nav.clientWidth) return;
  const rect=item.getBoundingClientRect(),box=nav.getBoundingClientRect();
  if (rect.left<box.left || rect.right>box.right)
    nav.scrollLeft+=rect.left-box.left+(rect.width-box.width)/2;
}
window.addEventListener('resize',placeNavigation);
function render(preserve = false) {
  const old = document.activeElement;
  const activeKey=old?.dataset.field;
  const opened=preserve ? [...document.querySelectorAll('#main details')].map(el=>el.open) : [];
  const scroll=window.scrollY;
  disposeMap?.();
  disposeMap=null;
  disposeEnm?.();
  disposeEnm=null;
  disposeCatalog?.();
  disposeCatalog=null;
  header();
  if ($('#navigation [aria-current=page]')?.dataset.page!==s.page) {
    paint('#navigation',navigation(s.page));
    placeNavigation();
  }
  paint('#main',pageView(s));
  paint('#progress',progress(s));
  document.title=($('#main h1')?.textContent || '工作台')+' · Sdmflow';
  drawInspector();
  if (s.page==='results' && s.summary) {
    if ($('#filter-files')) $('#filter-files').value=s.fileQuery;
    if ($('#file-group')) $('#file-group').value=s.fileGroup;
    showOutputs();
    disposeCatalog=mountCatalog(s.current,list(s.summary.files));
    bindGlmSelection(s.summary.metrics,s.runs.find(v=>v.id===s.current)?.kind==='validate');
    if (s.summary.enmeval) disposeEnm=mountEnmSummary(s.summary);
    disposeMap=mountMap(s.current,list(s.summary.layers),s.boot.upload_limit);
  }
  if (preserve) {
    document.querySelectorAll('#main details').forEach((el,i)=>{if (opened[i]) el.open=true;});
    if (old?.id) document.getElementById(old.id)?.focus({preventScroll:true});
    else if (activeKey) [...document.querySelectorAll('[data-field]')].find(el=>el.dataset.field===activeKey)?.focus({preventScroll:true});
    window.scrollTo(0,scroll);
  }
}
function go(page) {
  if (!s) return;
  report(null);
  s.page=page;
  if (steps.includes(page)||['enmeval','biomod'].includes(page)) s.lastEditor=page;
  render();
  $('#main').focus({preventScroll:true});
  window.scrollTo(0,0);
  $('#navigation [aria-current=page]')?.scrollIntoView({block:'nearest',inline:'nearest'});
  if (page==='results' && s.current && !s.summary) readResult(s.current);
  if (page==='history'||page==='projects') refresh(false).catch(report);
}
async function readResult(id) {
  const r=s.runs.find(item=>item.id===id);
  if (!r || r.status!=='completed') return;
  const request=++summaryRequest;
  try {
    const data=await api(runPath(id,'/summary'));
    if (!s || request!==summaryRequest || s.current!==id) return;
    s.summary=data;
    s.filePage=0;
    s.fileQuery='';
    s.fileGroup='';
    if (r.kind==='prepare' && samplingKey(s.project)===s.preparations.get(id)) {
      s.checkedKey=s.preparations.get(id);
      s.checked=data.validation_ready;
    }
    s.resultError='';
  } catch(error) {
    if (!s || request!==summaryRequest || s.current!==id) return;
    s.resultError=error.message;
  }
  if (s.page==='results') render(true); else drawInspector();
}
function viewRun(id) {
  s.current=id;
  s.summary=null;
  s.resultError='';
  go('results');
}

function openDraft(name,project,{saved=false,dirty=false,fresh=false,editor=null}={}) {
  const next=normalize(s.boot.defaults,project,{fresh});
  normalizeEnm(next);
  ++stamp;
  s.preparations.clear();
  s.submissions.clear();
  s.editor=editor && typeof editor==='object' && !Array.isArray(editor)?JSON.parse(JSON.stringify(editor)):{};
  s.lastProject=JSON.stringify(next);
  s.lastSampling=samplingKey(next);
  Object.assign(s,{draft:stamp,lastEditor:'data',name:name || '未命名工程',project:next,saved,dirty,table:next.table_columns.length>0,
    preview:null,bm:null,bmPreview:null,validateOnly:false,sourceEnm:null,source:'',sourceResponse:'',members:null,checked:null,checkedKey:null,groupDraft:null,aoaDraft:null,areaUndo:null,rangeUndo:null});
}
async function mayReplace() {
  return !s.dirty || !!await ask('替换当前草稿？',
    '未保存的更改会丢失。已保存版本和服务器任务不受影响。','替换草稿');
}
async function save() {
  if (s.page==='results' || !validDraft()) return;
  const name=s.name.trim();
  if (!name) { $('#project-name').focus(); throw new Error('请先填写工程名称。'); }
  const owner=s, draft=s.draft, snapshot=JSON.stringify([s.project,s.editor]);
  if (new TextEncoder().encode(JSON.stringify(s.editor)).length>1048576) throw new Error('编辑记录超过 1 MiB，请先导出几何并简化边界。');
  const result=await post('projects',{name,project:s.project,...(Object.keys(s.editor).length?{editor:s.editor}:{})});
  if (s!==owner) return;
  const unchanged=s.draft===draft && s.name.trim()===name && JSON.stringify([s.project,s.editor])===snapshot;
  if (unchanged) {
    s.name=result.name || name;
    s.dirty=false;
    s.saved=true;
    header();
  }
  toast(unchanged?'已保存工程新版本':'已保存此前版本，当前更改尚未保存');
  await refresh(true);
}

function showList() {
  const field=$('#find-list');
  if (!field) return;
  const term=field.value.toLowerCase().trim();
  const filter=item=>(item.name+' '+item.id).toLowerCase().includes(term);
  paint('#list',s.page==='history'?runRows(s.runs.filter(filter)):projectRows(s.projects.filter(filter)));
}
function schedulePoll() {
  clearTimeout(timer);
  if (s) timer=setTimeout(()=>refresh(false).catch(()=>{}),s.runs.some(active)?1500:15000);
}
async function refresh(force) {
  if (!s || (!force && historyBusy)) return;
  const state=s;
  const ticket=++s.listRevision;
  historyBusy=true;
  try {
    const [runs,projects]=await Promise.all([api('runs'),(force || s.page==='projects')?api('projects'):s.projects]);
    if (s!==state || ticket!==s.listRevision) return;
    const was=s.runs.find(v=>v.id===s.current);
    s.runs=byTime(runs);
    s.projects=byTime(projects);
    s.online=true;
    header();
    paint('#progress',progress(s));
    const current=s.runs.find(v=>v.id===s.current);
    if (s.page!=='results' && current?.status==='completed' && active(was) && !s.summary) {
      await readResult(current.id);
      if (s!==state || ticket!==s.listRevision) return;
    }
    if (s.page==='workflow' && !document.activeElement?.closest('#workflow-panel')) render(true);
    else if (s.page==='home' && (force || !document.activeElement?.closest('#main'))) render(true);
    else if (s.page==='results') {
      if (force || (current && (was?.status!==current.status || (active(current) && was.message!==current.message)))) {
        render(true);
        if (current && !s.summary) await readResult(current.id);
      }
    } else if (['history','projects'].includes(s.page) && (force || !document.activeElement.closest('#list'))) showList();

  } catch(error) {
    if (s===state) {s.online=false;header();}
    throw error;
  } finally {
    if (s===state && ticket===s.listRevision) {historyBusy=false;schedulePoll();}
  }
}
async function loadSource(id) {
  const replay=s.runs.some(r=>r.id===id && r.kind==='enmeval');
  Object.assign(s,{source:id,sourceResponse:'',members:null,sourceEnm:replay?{}:null});
  if (!id) return;
  const state=s;
  const [config,summary]=await Promise.all([api(runPath(id,'/config')),api(runPath(id,'/summary'))]);
  if (s!==state || s.source!==id) return;
  if (replay || config.kind==='enmeval') s.sourceEnm=summary.enmeval || {};
  s.members=list(summary.members);
  s.sourceResponse=config.project?.response || '';
  if (s.page==='projection') render(true);
}
async function submit(kind) {
  if (submitting || !validDraft()) return;
  const p=s.project;
  const fromArchive=['project','assemble'].includes(kind);
  const enm=kind==='enmeval',bm=kind==='biomod';
  if (!s.name.trim()) throw new Error('请先填写工程名称。');
  if (!fromArchive && !enm && !bm) {
    if (!p.observations) throw new Error('请在工程数据中选择观测记录表。');
    if (!p.layers.length && !p.table_columns.length) throw new Error('请添加环境图层或指定预测变量列。');
    checkAdvanced(p,kind);
    if (kind==='train'||kind==='validate') {
      const issue=glmIssue(p)||maxentIssue(p,s.boot);
      if (issue) throw new Error(issue);
      checkMaxnet(p);
    }
    const group=p.group_diagnostics;
    if (kind==='train' && group && !group.pooled_oof && !group.curve_points && !group.importance_reps) throw new Error('集合组诊断至少启用一项。请勾选合并留出评估、设置曲线取值点数或置换次数，或关闭该选项。');
    if (kind==='validate' && validationConflicts(p).length) throw new Error(validationConflicts(p).join(' '));
    if (kind==='train' && s.validateOnly) throw new Error('当前工程处于仅验证模式。请先返回模型设置选择运行方式。');
    if (['train','validate'].includes(kind) && !p.models.length) throw new Error('请至少选择一种可用算法。');
    if (['train','validate'].includes(kind) && s.checked===false) throw new Error('当前分折未通过核查。请修正后再训练。');
  } else if (fromArchive) {
    if (!s.source || !s.members) throw new Error('请先选择可读取的归档。');
    if (p.projection_members.some(m=>!s.members.includes(m))) throw new Error('归档成员已变化，请重新选择。');
    if (kind==='assemble' && !p.layers.length) throw new Error('重组时请提供当前环境图层或预测变量表。');
  }
  const revision=stamp, state=s, draft=s.draft, submittedKey=samplingKey(p), name=s.name.trim();
  const identical=enm || bm || !fromArchive && (kind==='train'||!list(p.climate_groups).length) && (p.tune||(!Object.keys(p.search).length && !Object.keys(p.grid).length));
  let project;
  if (fromArchive && s.sourceEnm) {
    if (kind!=='project' || !s.members.length) throw new Error('请选择可用的 ENMeval 归档。');
    if (!p.layers.length && !entries(p.scenarios).length) throw new Error('请先选择投影所需的新环境或情景。');
    const {layers,projection_members,scenarios,alignment,template,mask}=p;
    project={layers,projection_members,scenarios,alignment,template,mask};
  } else project=enm?enmRequest(s):bm?biomodRequest(s):runOptions(fromArchive?{...p,response:s.sourceResponse||p.response}:p,kind);
  if (fromArchive && !s.sourceEnm) {
    project.response=s.sourceResponse||p.response;
    project.aoa=false;
    delete project.bias_layer;
    delete project.screen;
    delete project.env_filter;
    delete project.env_keep;
    delete project.env_seed;
  }
  submitting=true;
  drawInspector();
  try {
    const r=await post('runs',{kind,name,project,source:fromArchive?s.source:undefined});
    if (s!==state) return;
    s.listRevision++;
    historyBusy=false;
    s.runs=[r,...s.runs.filter(v=>v.id!==r.id)];
    if (identical && s.draft===draft) s.submissions.set(r.id,{revision,name});
    if (kind==='prepare' && s.draft===draft && samplingKey(s.project)===submittedKey) {
      s.preparations.clear();
      s.preparations.set(r.id,submittedKey);
      if (s.checked===true) s.checked=null;
    }
    if (stamp===revision && s.name.trim()===name) {
      s.editor.stages={...s.editor.stages,[kind]:r.id};
      s.editor.stale=list(s.editor.stale).filter(k=>k!==kind);
      viewRun(r.id);
    }
    else paint('#progress',progress(s));
    schedulePoll();
  } finally { submitting=false; if (s) {header();drawInspector();} }
}
async function cancel(id) {
  const run=s.runs.find(v=>v.id===id);
  if (!active(run) || run.status==='cancelling') return;
  if (!await ask('取消'+kindText[run.kind]+'？',
      html`<p>${run.name}</p><small>请求发出后可能需要等待正在执行的拟合结束。已保存的结果不受影响。</small>`,'请求取消')) return;
  const value=await post(runPath(id,'/cancel'));
  if (!s) return;
  s.runs=s.runs.map(r=>r.id===id?value:r);
  render(true);
  schedulePoll();
}
function disconnect(message='') {
  authEpoch++;
  summaryRequest++;
  clearTimeout(timer);
  disposeMap?.();
  disposeMap=null;
  disposeEnm?.();
  disposeEnm=null;
  disposeCatalog?.();
  disposeCatalog=null;
  session.clear();
  s=null;
  historyBusy=false;
  document.querySelectorAll('dialog').forEach(d=>d.close());
  for (const id of ['main','progress','problem','navigation','toast','connection','dirty']) $('#'+id).replaceChildren();
  $('#project-name').value='';
  for (const id of ['run-kind','run-number','run-name']) $('#'+id).textContent='';
  $('#run-identity').title='';
  $('#back-draft').title='';
  $('#auth-error').textContent=message;
  $('#shell').hidden=true;
  $('#auth').hidden=false;
  $('#token').value='';
  $('#token').focus();
}
async function connect(token) {
  const ticket=++authEpoch;
  $('#login').disabled=true;
  $('#auth-error').textContent='';
  try {
    session.set(token.trim());
    const boot=await api('bootstrap',{login:true});
    if (ticket!==authEpoch) return;
    s={boot,projects:[],runs:[],submissions:new Map(),preparations:new Map(),summary:null,page:'home',listRevision:0,current:null,online:true};
    openDraft('未命名工程',{},{fresh:true});
    $('#auth').hidden=true;
    $('#token').value='';
    $('#shell').hidden=false;
    go('home');
    refresh(true).catch(report);
  } catch(error) {
    if (ticket===authEpoch) disconnect(error.message || '请检查访问令牌。');
  } finally { $('#login').disabled=false; }
}

async function chooseInput(key) {
  const [title,format,multiple]=fileSlots[key];
  const p=s.project,initial=multiple?p[key]:[key==='background_file'?p.enmeval?.background_file:p[key]];
  const type=key==='layers' && s.page==='projection' && s.source ? 'either' : format;
  const files=await chooseFiles({title,type,multiple,initial,limit:s.boot.upload_limit});
  if (!files || p!==s?.project) return;
  if (key==='background_file') {
    p.enmeval={...p.enmeval,background_file:files[0]};
    normalizeEnm(p);
    change(true);
    return render(true);
  }
  if (key==='evaluation' && p.evaluation!==files[0] && !(s.page==='enmeval' && p.enmeval?.partitions==='user'))
    delete s.editor.enmeval_user_evaluation;
  p[key]=multiple?files:files[0];
  if (key==='observations') s.preview=null;
  if (key==='layers') prunePairs(p);
  change();
  render(true);
}
function prunePairs(p) {
  const stacks=entries(p.prediction_stacks).length>0;
  const layers=stacks?p.prediction_stacks:{...p.scenarios,current:p.layers};
  const rasters=entries(layers).filter(([,paths])=>paths.length && paths.every(v=>/\.tiff?$/i.test(v))).map(([k])=>k);
  p.range_pairs=p.range_pairs.filter(([a,b])=>rasters.includes(a) && rasters.includes(b));
}
async function scene(group) {
  const p=s.project;
  const stack=group==='prediction_stacks';
  const name=await ask(stack?'添加预测栈':'添加环境情景',html`
    <label>情景名<input name="name" maxlength="80" required placeholder="${stack?'当前期填写 current':'例如 SSP245_2050'}" autofocus></label>
    <small>每个情景选择一组同名栅格或一个 CSV。</small>`,'选择文件',data=>{
      const name=data.get('name').trim();
      if (!/^[\p{L}\p{N}_-]+$/u.test(name) || ['__proto__','constructor','prototype'].includes(name)) throw new Error('请用中英文、数字、下划线或短横线命名。');
      if ((!stack && name.toLowerCase()==='current') || Object.keys(p[group]).some(v=>v.toLowerCase()===name.toLowerCase())) {
        throw new Error('情景名已存在或被占用。');
      }
      return name;
    });
  if (!name) return;
  const paths=await chooseFiles({title:name,type:'either',multiple:true,limit:s.boot.upload_limit});
  if (!paths || p!==s?.project) return;
  p[group][name]=paths;
  prunePairs(p);
  change();
  render(true);
}
async function editConfiguration() {
  const next=await ask('完整工程配置',html`<small>使用服务器逻辑路径。应用后替换草稿。为兼容旧工程，未填写的 MAXNET 迭代上限和重启开关分别按 600 次和关闭读取。</small>
    <label>Project JSON<textarea name="data" rows="16" spellcheck="false" required>${JSON.stringify(s.project,null,2)}</textarea></label>`,
    '应用配置',data=>{
      const object=JSON.parse(data.get('data'));
      if (!object || typeof object!=='object' || Array.isArray(object)) throw new Error('需要一个工程对象。');
      const parsed=normalize(s.boot.defaults,object);
      normalizeEnm(parsed);
      return parsed;
    },true);
  if (!next || !s) return;
  if (!s.editor.biomod || JSON.stringify(s.project.biomod)!==JSON.stringify(next.biomod)) {
    delete s.editor.biomod;
    s.bm=s.bmPreview=null;
  }
  if (s.project.evaluation!==next.evaluation) delete s.editor.enmeval_user_evaluation;
  s.project=next;
  Object.assign(s,{groupDraft:null,aoaDraft:null,areaUndo:null,rangeUndo:null,sourceEnm:null,source:'',sourceResponse:'',members:null});
  s.table=next.table_columns.length>0;
  s.preview=null;
  change();
  render(true);
}
function setTheme(value) {
  document.documentElement.dataset.theme=value;
  sessionStorage.setItem('sdmflow.theme',value);
}
async function settings() {
  const value=document.documentElement.dataset.theme;
  const data=await ask('外观与连接',html`
    <div class="appearance-settings"><label>显示模式<select name="theme">
      <option value="auto">跟随系统</option>
      <option value="light" ${value==='light' && 'selected'}>浅色</option>
      <option value="dark" ${value==='dark' && 'selected'}>深色</option></select></label>
    <div><b>Sdmflow ${s.boot.version}</b><small>${s.boot.data_configured?'已挂载只读数据目录':'未挂载外部数据目录，可上传本机文件。'}</small></div></div>
    ${connectionFields()}
    <label class="check"><input type="checkbox" name="exit">退出当前会话并清除访问令牌</label>`,'确定',undefined,true,bindConnection);
  if (!data) return;
  setTheme(data.get('theme'));
  if (data.has('exit') && await mayReplace()) disconnect();
}
async function act(action,d) {
  const p=s.project;
  const i=Number(d.index);
  switch(action) {
    case 'maxent-inner': {
      if (!validDraft()) return;
      const next=await editMaxent(s);
      if (!next || p!==s?.project) return;
      p.parameters.maxent_tuning=next;
      break;
    }
    case 'maxent-inner-off':delete p.parameters.maxent_tuning;break;
    case 'bm': {
      if (!validDraft()) return;
      const result=await biomodAction(s,d,()=>{
        if (s?.project===p) {change('biomod');render(true);}
      });
      if (!result || s?.project!==p) return;
      if (result!=='preview') change('biomod');
      if (s.page==='biomod' && validDraft()) render(true);
      return;
    }
    case 'clear':return report(null);
    case 'settings':return settings();
    case 'compare':return compareRuns(s.runs);
    case 'stages':return stageArchive(d.id);
    case 'area-archive':return areaArchive(p.mask);
    case 'workflow-validation':case 'workflow-train':
      s.validateOnly=action==='workflow-validation';
      return go('models');
    case 'candidates':{
      if (!validDraft()) return;
      const revision=stamp;
      const answer=await manageCandidates(s,d.id);
      if (!answer || s?.project!==p || revision!==stamp) return;
      if (answer.origin) return viewRun(answer.origin);
      if (answer.patch) {
        Object.assign(p,answer.patch);
        s.validateOnly=false;
        change();
        go('models');
        toast('已复制参数到草稿，尚未训练。');
        return;
      }
      if (answer.shortlist) s.editor.shortlist=answer.shortlist;
      else delete s.editor.shortlist;
      change();
      toast('候选标记已更新。请保存工程版本以便下次恢复。');
      return go('workflow');
    }
    case 'save':return save();
    case 'refresh':
      if (s.page==='results') s.summary=null;
      return refresh(true);
    case 'new':
    case 'import':
      if (!await mayReplace()) return;
      if (action==='import') {
        const files=await chooseFiles({title:'选择观测记录表',type:'csv',limit:s.boot.upload_limit});
        if (!files || !s) return;
        openDraft(nameOf(files[0]).replace(/\.csv$/i,'').slice(0,80),{observations:files[0]},{dirty:true,fresh:true});
      } else openDraft('未命名工程',{},{fresh:true});
      return go('data');
    case 'example':
    case 'open':
    case 'config':
    case 'reuse': {
      const origin=s.submissions.get(d.id);
      if (action==='config' && stamp===origin?.revision && origin?.name===s.name.trim()) {
        const task=s.runs.find(r=>r.id===d.id);
        s.validateOnly=task?.kind==='validate';
        return go(d.target || (['enmeval','biomod'].includes(task?.kind)?task.kind:s.validateOnly?'models':'data'));
      }
      if (!await mayReplace()) return;
      const revision=stamp, priorName=s.name, owner=s;
      const result=await (action==='example' ? post('example') :
        api(action==='open'?'projects/'+segment(d.id):runPath(d.id,'/config')));
      if (s!==owner || (revision!==stamp || priorName!==s.name) && !await mayReplace()) return;
      const replay=action==='reuse' && result.kind==='enmeval';
      if (replay) openDraft((result.name+' · 投影').slice(0,80),{},{fresh:true});
      else openDraft(result.name,result.project,{saved:action==='open',dirty:action==='example',fresh:action==='example',editor:result.editor});
      if (result.kind && d.id) s.editor.stages={[result.kind]:d.id};
      if (result.kind==='enmeval' && s.project.enmeval?.partitions==='user' && s.project.evaluation)
        s.editor.enmeval_user_evaluation=true;
      const savedArea=s.editor.applied;
      if (typeof savedArea?.before?.observations==='string' && savedArea.after?.mask===s.project.mask &&
          savedArea.after?.observations===s.project.observations) {
        s.areaUndo={before:{observations:savedArea.before.observations,mask:savedArea.before.mask??null},
          after:{observations:s.project.observations,mask:s.project.mask}};
      }
      s.validateOnly=result.kind==='validate';
      if (action==='reuse' || result.source) {
        const task=loadSource(action==='reuse'?d.id:result.source);
        go('projection');
        return task;
      }
      if (s.summary && d.id===s.current && s.summary.validation_ready!=null) {
        s.checked=s.summary.validation_ready;
        s.checkedKey=samplingKey(s.project);
      }
      return go(d.target || (['enmeval','biomod'].includes(result.kind)?result.kind:result.editor?.biomod && result.project?.biomod?'biomod':s.validateOnly?'models':'data'));
    }
    case 'batch-species':{
      if (submitting || !validDraft()) return;
      const owner=s;
      return batchSpecies(s,()=>{if (s===owner) refresh(true).catch(report);});
    }
    case 'area-open':
    case 'range-open':{
      if (!validDraft()) return;
      const revision=stamp,area=action==='area-open';
      const result=await (area?createArea({...p,...s.areaUndo?.before},s.editor):estimateRange(p));
      if (!result || p!==s?.project || stamp!==revision) return;
      if (area) {
        delete s.editor.geojson;
        delete s.editor.vertices;
        Object.assign(s.editor,result.editor);
        if (!result.patch) {toast('草图已保留，请保存工程版本。');break;}
      }
      const patch=area?result.patch:result;
      const before=Object.fromEntries(Object.keys(patch).map(k=>[k,p[k]]));
      if (area) {
        s.areaUndo={before:s.areaUndo?.before || before,after:patch};
        s.editor.applied=s.areaUndo;
      } else s.rangeUndo={before,after:patch};
      Object.assign(p,patch);
      if (area) s.preview=null;
      toast(area?'已采用派生掩膜和记录，请重新核查。':'已采用建议网格边长，请重新核查。');
      break;
    }
    case 'area-undo':
    case 'range-undo':{
      const key=action==='area-undo'?'areaUndo':'rangeUndo';
      if (!s[key] || entries(s[key].after).some(([k,v])=>p[k]!==v)) throw new Error('输入已变化，请重新核对当前设置。');
      Object.assign(p,s[key].before);
      s[key]=null;
      if (key==='areaUndo') {s.preview=null;delete s.editor.applied;}
      break;
    }
    case 'package-reference':{
      if (!validDraft()) return;
      const revision=stamp;
      const patch=await referencePreset(p);
      if (!patch || s?.project!==p || revision!==stamp) return;
      Object.assign(p,patch);
      toast('对照配置已应用到草稿，请核对后手动训练。');
      break;
    }
    case 'maxnet-review':{
      if (!validDraft()) return;
      if (!reviewMaxnet(p)) return toast('当前草稿已使用复查设置，请手动训练。');
      toast('已启用自适应重启，MAXNET 迭代上限 '+fmt(p.parameters.maxnet_iterations)+' 次。尚未开始训练。');
      break;
    }
    case 'advanced':{
      if (!validDraft()) return;
      const revision=stamp;
      const patch=await advanced(d.task,p,d.index===''?-1:i);
      if (!patch || p!==s?.project || stamp!==revision) return;
      Object.assign(p,patch);
      break;
    }
    case 'raster':return inspectRaster(p);
    case 'preview': {
      if (s.preview) {s.preview=null;return render(true);}
      const path=p.observations;
      const value=await api('preview?'+query({path}));
      if (p!==s?.project || p.observations!==path) return;
      s.preview=value;
      return render(true);
    }
    case 'pick':return chooseInput(d.key);
    case 'remove-file':
      if (d.key==='background_file') {
        p.enmeval.background_file=null;
        change(true);
        return render(true);
      }
      if (d.key==='evaluation' && !(s.page==='enmeval' && p.enmeval?.partitions==='user'))
        delete s.editor.enmeval_user_evaluation;
      if (Array.isArray(p[d.key])) p[d.key].splice(i,1);
      else p[d.key]=d.key==='observations'?'':null;
      if (d.key==='observations') s.preview=null;
      if (d.key==='layers') prunePairs(p);
      break;
    case 'scene':return scene(d.group);
    case 'clean-members':p.projection_members=p.projection_members.filter(name=>s.members.includes(name));break;
    case 'remove-scene':
      if (d.group==='scenarios' && p.climate_groups.some(g=>Object.values(g.scenarios).includes(d.name))
        && !await ask('该情景已用于气候模式比较','移除情景后该组需要重新配置。保留比较组供后续编辑。','移除情景')) return;
      delete p[d.group][d.name];
      prunePairs(p);
      break;
    case 'add-pair':{
      const a=$('#from').value, b=$('#to').value;
      if (a===b || p.range_pairs.some(([x,y])=>x===a && y===b)) throw new Error('请选择两个不同的情景，避免重复方向。');
      p.range_pairs.push([a,b]);
      break;
    }
    case 'remove-pair':p.range_pairs.splice(i,1);break;
    case 'raw':return editConfiguration();
    case 'add-rule':{
      const rule=await addRule(p,s.boot);
      if (!rule || p!==s?.project) return;
      p.ensemble_rules.push(rule);break;
    }
    case 'remove-rule':p.ensemble_rules.splice(i,1);break;
    case 'search-example':fillSearch(p,d.name); break;
    case 'search-clear':clearSearch(p);break;
    case 'undo-clear':undoClear(p);break;
    case 'remove-search':
      if (!await ask('移除 '+d.name+' 的联合网格？','只修改当前草稿。已保存版本不受影响。','移除')) return;
      delete p.search[d.name];
      break;
    case 'tune-grid':{
      const next=await editGrid(p);
      if (!next || p!==s?.project) return;
      p.search=next;
      toast('联合网格已应用至草稿');
      break;
    }
    case 'run':return viewRun(d.id);
    case 'all-results':return viewRun(null);
    case 'biomod':case 'enmeval':case 'prepare':case 'validate':case 'train':case 'project':case 'assemble':return submit(action);
    case 'cancel':return cancel(d.id);
    case 'scaled-files': {
      s.fileGroup='';
      s.fileQuery='scaled/';
      s.filePage=0;
      $('#file-group').value='';
      $('#filter-files').value=s.fileQuery;
      showOutputs();
      $('#filter-files').focus();
      return;
    }
    case 'file-page':{
      s.filePage=i;
      showOutputs();
      $('#output-library').scrollIntoView({block:'start'});
      $('#file-group').focus({preventScroll:true});
      return;
    }
    case 'lambdas':return viewLambdas();
    case 'enm-points':return pointsDialog(s.current,s.summary.files[i],s.summary.enmeval);
    case 'plot':return viewPlot(s.current,s.summary.files[i]);
    case 'check-table':{
      const element=$('#main [data-act="check-table"][data-index="'+i+'"]');
      const index=Number(document.getElementById(element.id+'-file')?.value ?? i);
      const file=s.summary.files[index];
      return viewTable(s.current,file.path,file.size);
    }
    case 'table':return viewTable(s.current,s.summary.files[i].path,s.summary.files[i].size);
    case 'download':{
      const path=s.summary.files[i].path;
      return download(runPath(s.current,'/file?'+query({path})),nameOf(path),s.summary.files[i].size);
    }
    case 'portable':{
      const id=d.id;
      const confirmed=await ask('导出含原始数据的工程？',html`
        <p>迁移 ZIP 包含观测记录、环境输入、工程设置和结果，可能含有位置、作者及历史路径信息。</p>
        <small>下载供自己迁移使用。共享前请核实文件内容和数据授权。只需结果时，请选择“下载结果包”。</small>`,'导出含数据的 ZIP');
      if (!confirmed || !s) return;
      return download(runPath(id,'/portable'),'Sdmflow-Portable-'+id+'.zip');
    }
    case 'archive':{
      const estimated=s.summary?.files?.reduce((n,f)=>n+Number(f.size||0),0);
      return download(runPath(d.id,'/archive'),'Sdmflow-'+d.id+'.zip',estimated);
    }
    default:return;
  }
  change();
  render(true);
}
async function changed(el) {
  const p=s.project;
  if (el.id==='enm-user-evaluation') {
    if (!validDraft()) {el.checked=!el.checked;return;}
    if (el.checked) s.editor.enmeval_user_evaluation=true;
    else delete s.editor.enmeval_user_evaluation;
    if (s.editor.stages?.enmeval) s.editor.stale=[...new Set([...list(s.editor.stale),'enmeval'])];
    change(true);
    return render(true);
  }
  if (el.dataset.bm) {
    if (el.tagName!=='SELECT' && el.type!=='checkbox') return;
    if (!validDraft()) {
      if (el.type==='checkbox') el.checked=!el.checked;
      else el.value=el.querySelector('[selected]')?.value ?? el.options[0].value;
      return;
    }
    if (updateBiomod(s,el)) {change('biomod');render(true);}
    return;
  }
  if (el.dataset.enm) {
    if (el.tagName!=='SELECT' && el.type!=='checkbox') return;
    if (!validDraft()) {
      if (el.type==='checkbox') el.checked=!el.checked;
      else if (p.enmeval) el.value=p.enmeval[el.dataset.enm];
      else el.value=el.querySelector('[selected]')?.value ?? el.options[0].value;
      return;
    }
    if (updateEnm(p,el)) {
      change(true);
      if (['algorithm','partitions','do_clamp','mess','mess_reference','aicc_domain'].includes(el.dataset.enm)) render(true);
    }
    return;
  }
  if (el.id==='file-group') {
    s.fileGroup=el.value;
    s.filePage=0;
    showOutputs();
    return;
  }
  if (el.id==='validate-only') {
    s.validateOnly=el.checked;
    return render(true);
  }
  if (el.dataset.field==='aoa') {
    p.aoa=el.checked;
    if (!p.aoa) {s.aoaDraft=p.aoa_options;delete p.aoa_options;}
    else if (s.aoaDraft) p.aoa_options=s.aoaDraft;
  } else if (el.id==='glm-tuning') {
    if (el.checked) p.parameters.glm_tuning={do_formula:true,do_step_aic:true,metric_aic:'AIC',
      metric_eval:['binary','presence'].includes(p.response)?'TSS':'RMSE'};
    else p.parameters.glm_tuning=null;
  } else if (el.id==='group-diagnostics') {
    if (el.checked) p.group_diagnostics=s.groupDraft || {variables:[],groups:[],importance_reps:1,curve_points:100,curve_fixed:'mean',pooled_oof:false};
    else {s.groupDraft=p.group_diagnostics;p.group_diagnostics=null;}
  } else if (el.id==='source-mode') {
    const table=el.value==='table';
    if ((p.layers.length || p.table_columns.length || p.mask || p.template || p.bias_layer) && !await ask(
        '切换环境数据来源？','将清除环境图层或变量列、网格模板、掩膜、调查强度和相关配对。变量筛选与分箱需按新输入重新核对。原始文件保留。','切换')) return render(true);
    s.table=table;
    Object.assign(p,{layers:[],table_columns:[],mask:null,template:null,priority_masks:[],aggregation:1,bias_layer:null});
    prunePairs(p);
  } else if (el.id==='run-source') {
    const id=el.value;
    if (s.source && id!==s.source && (p.projection_members.length || entries(p.prediction_stacks).length)) {
      if (!await ask('切换模型来源？','切换会清空所选归档成员及其预测栈。','切换')) return render(true);
      p.projection_members=[];
      p.prediction_stacks={};
      prunePairs(p);
      change();
    }
    const task=loadSource(id);
    render(true);
    try { await task; }
    catch(error) { if (s && s.source===id) {s.source='';render(true);} throw error; }
    return;
  } else if (el.dataset.array) {
    const key=el.dataset.array;
    if (el.checked) p[key]=[...new Set([...p[key],el.value])];
    else {
      if (key==='models' && (p.search[el.value] || p.grid[el.value] || p.models_pa[el.value] || p.climate_groups.some(g=>g.models.includes(el.value))) &&
        !await ask('取消选择 '+el.value+'？','将移除该算法的候选网格和背景组分配。若气候比较组引用此算法，请重新配置对应组。','移除')) {
        el.checked=true;
        return;
      }
      p[key]=p[key].filter(v=>v!==el.value);
      if (key==='models') for (const spec of [p.models_pa,p.grid,p.search]) delete spec[el.value];
    }
    change();
    if (key==='models') {
      const model=el.value;
      render(true);
      [...document.querySelectorAll('[data-array=models]')].find(item=>item.value===model)?.focus({preventScroll:true});
    }
    return;
  } else if (el.dataset.field==='response') {
    if (!await ask('切换响应类型？',
        '将重设算法、调参空间、权重和集合规则，并移除不兼容的采样、气候比较和投影设置。','切换')) return render(true);
    changeResponse(p,el.value,s.boot);
    s.groupDraft=null;
  } else if (el.dataset.field && (el.type==='checkbox' || el.tagName==='SELECT')) {
    if (el.dataset.field==='pseudo_absence' && el.value!=='random' && p.bias_layer) {
      if (!await ask('切换背景抽样方式？','调查强度图层仅支持随机背景。切换将移除草稿中的调查强度设置。','切换')) return render(true);
      p.bias_layer=null;
    }
    updateField(p,el);
  } else return;
  change();
  if (!el.dataset.field || el.dataset.field.startsWith('parameters.glm_tuning.') || ['cv','weights','response','pseudo_absence','tune','aoa','reference_options','formula','member_source','selection_dataset','parameters.maxnet_solver','parameters.ann_optimizer','dnn_recipe','group_diagnostics.pooled_oof'].includes(el.dataset.field)) render(true);
}

$('#shell').addEventListener('click',async event=>{
  const jump=event.target.closest('a[data-jump]');
  if (jump) {
    event.preventDefault();
    const destination=document.getElementById(jump.dataset.jump);
    if (destination) {
      destination.scrollIntoView({block:'center'});
      if (!destination.disabled) destination.focus({preventScroll:true});
      else toast(destination.title || '请先处理当前设置中的提示。');
    }
    return;
  }
  const el=event.target.closest('button[data-act],button[data-page]');
  if (!s || !el || el.disabled) return;
  const {act:action,page}=el.dataset;
  if (page) {
    if (validDraft()) go(page);
    return;
  }
  if (actionsInFlight.has(action)) return;
  report(null);
  actionsInFlight.add(action);
  el.setAttribute('aria-busy','true');
  try { await act(action,el.dataset); }
  catch(error) { if (s) report(error); }
  finally { actionsInFlight.delete(action); el.removeAttribute('aria-busy'); }
});
$('#shell').addEventListener('input',event=>{
  const el=event.target;
  if (!s) return;
  if (el.dataset.bm && el.type!=='checkbox' && el.tagName!=='SELECT') {
    if (updateBiomod(s,el)) change('biomod');
    else biomodPlan(s,submitting);
    return;
  }
  if (el.dataset.enm && el.type!=='checkbox' && el.tagName!=='SELECT') {
    if (updateEnm(s.project,el)) change(true);
    else refreshPlan(s,submitting);
    return;
  }
  if (el.id==='project-name') {
    s.name=el.value;
    s.dirty=true;
    header();
  } else if (el.id==='find-list') showList();
  else if (el.id==='filter-files') {s.fileQuery=el.value;s.filePage=0;showOutputs();}
  else if (el.dataset.field && el.tagName==='INPUT' && el.type!=='checkbox') {
    updateField(s.project,el);
    change();
  }
});
$('#shell').addEventListener('change',event=>{
  if (s) changed(event.target).catch(report);
});
document.addEventListener('keydown',event=>{
  if (!s || $('dialog[open]') || event.isComposing) return;
  if (event.altKey && /^[1-5]$/.test(event.key)) {
    event.preventDefault();
    if (validDraft()) go([...steps,'results'][Number(event.key)-1]);
  }
  if ((event.ctrlKey||event.metaKey) && event.key.toLowerCase()==='s') {
    event.preventDefault();
    if (s.page==='results') toast('当前正在查看运行记录。请返回草稿后保存版本。');
    else $('#save').click();
  }
});
window.addEventListener('beforeunload',event=>{
  if (s?.dirty) { event.preventDefault(); event.returnValue=''; }
});
window.addEventListener('sdm-expired',()=>disconnect('会话已失效，请重新连接。'));
document.addEventListener('visibilitychange',()=>{if (s && !document.hidden) refresh(false).catch(()=>{});});
$('#auth-form').onsubmit=e=>{ e.preventDefault(); if ($('#token').value.trim()) connect($('#token').value); };
document.querySelectorAll('[data-logo]').forEach(el=>paint(el,icon('logo')));
paint('#options',icon('settings'));
try {
  setTheme(sessionStorage.getItem('sdmflow.theme') || 'auto');
  const token=session.get();
  if (token) connect(token); else $('#token').focus();
} catch {
  $('#auth-error').textContent='请允许此站点在当前标签页使用会话存储。';
}
api('health').then(info=>$('#version').textContent='Sdmflow '+info.version)
  .catch(()=>$('#version').textContent='暂时无法连接服务器。');

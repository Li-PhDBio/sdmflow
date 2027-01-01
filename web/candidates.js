import {api,runPath} from './api.js';
import {normalize} from './forms.js';
import {$,html,dialog,ask,paint,shortId,option,message,tabular,list,entries,date} from './ui.js';

const measures={rank:'原排名',score:'优化分数',auc:'AUC',or10:'OR10',or_mtp:'OR MTP',ncoef:'非零系数',aicc:'AICc',
  delta_aicc:'ΔAICc',aic_weight:'AICc 权重'};
const number=v=>Number.isFinite(v)?String(Number(v.toPrecision(6))):'—';
const score=(r,key)=>key==='aic_weight'?r.aic_weight??r.weight:r[key];
const params=r=>r.parameters || {};
const display=r=>entries(params(r)).map(([k,v])=>k+' = '+JSON.stringify(v)).join('，');
const winner=(r,f)=>r.selected===true || r.id===f.winner;
const usable=r=>r.eligible===true && !r.error && Object.keys(params(r)).length>0;
const foldName=f=>(f.algorithm || 'MAXNET')+' · '+f.id+(String(f.id).endsWith('RUN0')?'（全量）':'');
function reason(r,f) {
  if (r.error) return r.error;
  if (r.exclusion || r.reason) {
    const why=r.exclusion || r.reason;
    const known={nonconvergence:'未满足收敛要求',not_converged:'未收敛',or10_above_limit:'OR10 超过设定上限',
      nonfinite_aicc:'AICc 未定义',fit_failed:'拟合未完成',missing_aicc:'缺少 AICc'};
    return known[why]||why;
  }
  if (winner(r,f)) return '原始规则首选';
  return r.eligible?'符合条件，未居首位':'未通过筛选';
}
function canonical(value) {
  return JSON.stringify(value??null,(_,v)=>v&&typeof v==='object'&&!Array.isArray(v)?
    Object.fromEntries(entries(v).sort(([a],[b])=>a.localeCompare(b))):v);
}
function compatible(a,b,algo) {
  if (!a.models.includes(algo) || !b.models.includes(algo)) return '当前草稿未选择 '+algo;
  const keys=['observations','evaluation','response','na_rm','table_columns','layers','mask','template','categorical','alignment',
    'seed','cv','cv_group','cv_block_km','cv_buffer_km','cv_repetitions','cv_series_length','folds','training_fraction','cv_column',
    'calibration_column','pa_column','pa_repetitions','pa_seed','weights','prevalence','background','background_sizes',
    'pseudo_absence','bias_layer','screen','env_filter','env_keep','env_seed','thin_km','deduplicate','reference_sampling',
    'models_pa','min_km','max_km','aggregation','priority_masks','factor_priority','balance','scale_models','reference_options','bigboss_options'];
  const differences=keys.filter(k=>canonical(a[k])!==canonical(b[k]));
  for (const k of ['maxnet_solver','ann_optimizer']) if ((algo==='ANN'&&k==='ann_optimizer'||algo==='MAXNET'&&k==='maxnet_solver') &&
    a.parameters[k]!==b.parameters[k]) differences.push(k);
  if (algo==='DNN' && a.dnn_recipe!==b.dnn_recipe) differences.push('dnn_recipe');
  return differences.length?'当前草稿与来源运行不匹配，请核对 '+differences.join('、'):'';
}
function candidatePatch(p,algo,candidate) {
  if (!usable(candidate)) throw new Error('候选无效，不能复制。');
  const top=['ridge','formula','interactions','sre_quantile'];
  const tree=['trees','min_leaf','depth','mtry','cta_cp','cta_depth','cta_min_leaf','cta_min_split','gbm_depth','gbm_min_leaf',
    'gbm_shrinkage','gbm_subsample','lambda','gamma','subsample','shrinkage'];
  const options=['ann_units','learning_rate','decay','epochs','batch','dnn_layers','smoothing','mars_penalty','fda_penalty',
    'maxnet_features','maxnet_iterations','maxnet_penalty','maxent_penalty','maxent_iterations'];
  const patch={tune:false};
  const overridden=['GLM','SRE','CTA','RF','RFd','GBM','XGBOOST','MARS','DNN'].includes(algo);
  if (overridden && p.reference_options) patch.reference_options=false;
  if (overridden && p.bigboss_options) patch.bigboss_options=false;
  for (const [key,value] of entries(params(candidate))) {
    if (value==null || typeof value==='object' && !Array.isArray(value)) throw new Error('参数值不可用。');
    if (top.includes(key)) patch[key]=value;
    else if (tree.includes(key)) (patch.tree??={...p.tree})[key]=value;
    else if (options.includes(key)) (patch.parameters??={...p.parameters})[key]=value;
    else throw new Error('无法识别候选参数 '+key);
    if (key==='batch') patch.parameters.dnn_auto_batch=false;
    if (key==='depth' && ['RF','RFd'].includes(algo) && p.tree.rf_reference) patch.tree.rf_depth_limit=value;
  }
  return patch;
}

export function manageCandidates(s,runId) {
  const available=s.runs.filter(r=>['validate','train'].includes(r.kind)&&r.status==='completed');
  if (!available.length) throw new Error('请先完成包含联合调参的训练或验证。');
  const saved=s.editor?.shortlist;
  return new Promise(resolve=>{
    const d=dialog('候选管理与比较',html`
      <div class="fields">
        <label>来源运行<select id="candidate-run">${available.map(r=>option(r.id,
          r.name+' · '+date(r.created)+' · '+shortId(r.id),runId))}</select></label>
        <label>算法与外层折<select id="candidate-fold"></select></label>
      </div>
      <div id="candidate-info"></div>
      <div class="candidate-tools">
        <label>排序<select id="candidate-sort">${entries(measures).map(([k,v])=>option(k,v,'rank'))}</select></label>
        <button class="utility" type="button" id="candidate-direction">升序</button>
        <label>筛选<select id="candidate-filter"><option value="all">全部候选</option>
          <option value="eligible">符合条件</option><option value="excluded">未入选原因</option>
          <option value="converged">已收敛</option></select></label>
        <label class="check"><input id="candidate-only" type="checkbox">仅比较标记项</label>
      </div>
      <div id="candidate-table" aria-live="polite"></div>
      <small>仅在同一外层折内比较。AICc、ΔAICc 和权重按原训练背景域解释。缺失值显示为“—”。复制只写入草稿，不改变原赢家或重训。标记需先保留到草稿，再保存工程版本。</small>`,'保留标记到草稿',true);
    d.classList.add('candidate-dialog');
    const el=id=>$('#candidate-'+id,d), box=el('table'), info=el('info'), choose=el('fold'), run=el('run');
    const save=$('[type=submit]',d),error=$('.inline-error',d);
    save.id='candidate-save';
    let folds=[],current,source,controller,reverse=false,marked=new Set(),block='';
    const pending=new Map();
    let availableMeasures={};
    const restoring=()=>saved?.run_id===run.value && saved.fold===current.id && (!saved.algorithm||saved.algorithm===(current.algorithm||'MAXNET'));
    const identity=f=>JSON.stringify([run.value,f.algorithm||'MAXNET',f.id]);
    function finish(value) { d.close(); resolve(value); }
    function draw() {
      if (!current) return;
      const sort=el('sort').value,filter=el('filter').value;
      const rows=list(current.rows).map((r,i)=>({r,i})).filter(({r})=>{
        if (el('only').checked && !marked.has(r.id)) return false;
        return filter==='all' || (filter==='converged'?r.converged===true:filter==='eligible'?r.eligible:!r.eligible);
      });
      rows.sort(({r:a},{r:b})=>{
        const x=score(a,sort),y=score(b,sort);
        if (!Number.isFinite(x)||!Number.isFinite(y)) return Number.isFinite(x)?-1:Number.isFinite(y)?1:0;
        return (reverse?-1:1)*(x-y);
      });
      const inner=current.kind==='maxent_inner' ||
        current.algorithm==='MAXENT' && (s.project.parameters.maxent_tuning||source.parameters.maxent_tuning);
      const best=current.rows.find(r=>winner(r,current));
      const order=list(current.order).map(k=>measures[k]||k).join(' → ');
      paint(info,html`<b>${best?'原赢家 #'+best.id:'没有已确认赢家'}</b> · 已标记 ${marked.size} 项
        <small>原优先级 · ${order || '见候选审计记录'}。改变显示顺序不会重新选模。</small>
        <small>${current.max_or10!=null?'OR10 上限 '+current.max_or10+' · ':''}${current.require_convergence?'要求收敛 · ':''}来源 ${current.path}</small>
        ${!!inner && message('MAXENT 折内选参同时使用 FC 和 RM。请在模型页通过“配置选参”核对完整组合，避免只复制单个参数。')}
        ${block && html`${message(block,'warn')}<button class="link" type="button" id="candidate-origin">查看来源运行与工程配置</button>`}`);
      if (el('origin')) el('origin').onclick=()=>finish({origin:run.value});
      save.disabled=!!block || (!marked.size && !restoring());
      paint(box,rows.length?tabular(['标记','编号','候选参数','结果 / 原因',...Object.values(availableMeasures),'收敛','操作'],
        rows.map(({r,i})=>[
          html`<input type="checkbox" aria-label="标记候选 ${r.id}" data-mark="${i}" ${marked.has(r.id)&&'checked'}>`,
          '#'+r.id,display(r)||'—',html`${winner(r,current)&&html`<b>原赢家 · </b>`}${reason(r,current)}
            ${r.aicc_status && r.aicc==null && html`<small>${r.aicc_status}</small>`}`,
          ...Object.keys(availableMeasures).map(k=>number(score(r,k))),r.converged==null?'—':r.converged?'是':'否',
          inner?'仅查看':html`<button type="button" class="link" data-apply-candidate="${i}" ${(!usable(r)||block)&&'disabled'}>复制参数</button>`])):'没有符合筛选条件的候选。');
    }

    function selectFold() {
      current=folds[Number(choose.value)];
      if (!current) return;
      const algo=current.algorithm||'MAXNET',key=identity(current);
      block=compatible(s.project,source,algo);
      const restored=restoring();
      availableMeasures=Object.fromEntries(entries(measures)
        .filter(([k])=>['score','rank'].includes(k)||current.rows.some(r=>Number.isFinite(score(r,k))))
        .map(([k,v])=>[k,k==='score' && current.metric?'优化 · '+current.metric:v]));
      paint(el('sort'),entries(availableMeasures).map(([k,v])=>option(k,v,'rank')));
      reverse=false;
      el('direction').textContent='升序';
      marked=pending.get(key) || new Set(restored?list(saved.ids).filter(id=>current.rows.some(r=>r.id===id)):[]);
      pending.set(key,marked);
      error.textContent='';
      el('only').checked=false;
      draw();
    }
    async function load() {
      controller?.abort();
      const ctrl=controller=new AbortController();
      const id=run.value;
      current=null;folds=[];choose.replaceChildren();save.disabled=true;
      error.textContent='';info.replaceChildren();box.textContent='正在核对候选记录…';
      try {
        const [data,cfg]=await Promise.all(['candidates','config'].map(key=>api(runPath(id,'/'+key),{signal:ctrl.signal})));
        if (!d.open||ctrl.signal.aborted) return;
        source=normalize(s.boot.defaults,cfg.project);
        folds=list(data.folds).filter(f=>list(f.rows).length);
        if (!folds.length) throw new Error('该运行没有可读取的候选表。请开启调参并保存候选审计。');
        const pick=saved?.run_id===id?folds.findIndex(f=>f.id===saved.fold&&(!saved.algorithm||f.algorithm===saved.algorithm)):-1;
        paint(choose,folds.map((f,i)=>option(i,foldName(f),Math.max(0,pick))));
        selectFold();
      } catch(e) {if (!ctrl.signal.aborted) paint(box,message(e.message,'warn'));}
    }
    run.onchange=load;
    choose.onchange=selectFold;
    el('direction').onclick=()=>{reverse=!reverse;el('direction').textContent=reverse?'降序':'升序';draw();};
    el('sort').onchange=()=>{
      reverse=['auc','aic_weight'].includes(el('sort').value) || (el('sort').value==='score' && !['RMSE','MSE','MAE','Max_error','FAR','POFD'].includes(current?.metric));
      el('direction').textContent=reverse?'降序':'升序';
      draw();
    };
    el('filter').onchange=el('only').onchange=draw;
    box.onchange=e=>{
      if (!current||!e.target.hasAttribute('data-mark')) return;
      const row=current.rows[+e.target.dataset.mark];
      if (e.target.checked) marked.add(row.id); else marked.delete(row.id);
      const x=$('.table-scroll',box)?.scrollLeft;
      draw();
      const next=$('.table-scroll',box);
      if (next) next.scrollLeft=x||0;
    };
    box.onclick=async e=>{
      const button=e.target.closest('[data-apply-candidate]');
      if (!button||!current||block) return;
      const row=current.rows[+button.dataset.applyCandidate],algo=current.algorithm||'MAXNET';
      try {
        const patch=candidatePatch(s.project,algo,row);
        if (await ask('复制候选参数到当前草稿？',html`<p>${foldName(current)} · 候选 #${row.id}</p>
          <p>${display(row)}</p>
          ${(patch.reference_options===false || patch.bigboss_options===false) &&
            message('当前参考预设会覆盖 '+algo+' 的手工参数。确认复制将同时关闭'+(patch.reference_options===false?'全局参考参数':'旧版 Bigboss 预设')+'，所选算法均改用草稿设置。请逐项核对，其他算法的行为也可能变化。','warn')}
          <small>确认后关闭当前工程的联合调参，保留搜索网格。仅复制所列参数，不保证重现原运行的其他设置。历史任务保持不变。</small>`,
          '确认复制')) finish({patch});
      } catch(ex) {error.textContent=ex.message;}
    };
    $('form',d).onsubmit=async e=>{
      e.preventDefault();
      if (save.disabled||!current||block) return;
      if (saved && !restoring() && !await ask('替换原候选标记？','每个工程版本保留一组折内候选。原有工程版本不受影响。','替换')) return;
      finish({shortlist:marked.size?{run_id:run.value,fold:current.id,algorithm:current.algorithm||'MAXNET',ids:[...marked]}:null});
    };
    d.onclose=()=>{controller?.abort();resolve(null);};
    load();
  });
}

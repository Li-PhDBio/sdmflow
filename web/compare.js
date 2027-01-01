import {api,runPath} from './api.js';
import {$,html,list,entries,option,message,tabular,paint,dialog,date,nameOf} from './ui.js';
import {responses,cvNames,legacyMaxnet} from './forms.js';
import {densityOptions} from './advanced.js';

function matchDigest(a,b) {
  const valid = value => typeof value==='string' && /^[0-9a-f]{64}$/i.test(value);
  return valid(a) && valid(b) ? (a.toLowerCase()===b.toLowerCase()?'相同':'不同') : '未确认';
}
function variables(p) {
  return list(p.table_columns).length ? p.table_columns :
    list(p.layers).map(name => nameOf(name).replace(/\.tiff?$/i,''));
}
function printable(value) {
  if (value==null) return '—';
  if (typeof value==='boolean') return value?'是':'否';
  if (typeof value==='object') return JSON.stringify(value);
  return String(value);
}
function differences(a,b) {
  const changes=[];
  function visit(x,y,path) {
    if (Object.is(x,y)) return;
    const object=v=>v!=null && typeof v==='object' && !Array.isArray(v);
    if (object(x) || object(y)) {
      for (const k of new Set([...Object.keys(x||{}),...Object.keys(y||{})])) {
        visit(x?.[k],y?.[k],path+'.'+k);
      }
    } else if (JSON.stringify(x)!==JSON.stringify(y)) {
      changes.push([path,printable(x),printable(y)]);
    }
  }
  const fields=['models','formula','interactions','ridge','sre_quantile','tree','parameters',
    'reference_options','dnn_recipe','bigboss_options','scale_models','weights','prevalence',
    'tune','grid','search','tuning_metric','auto_threshold','cutoff','min_auc','ensemble','ensemble_rules',
    'em_by','member_source','selection_dataset','selection_metric','score_threshold','weight_decay',
    'na_rm','ensemble_na_rm','importance_variables','curve_variables','diagnostic_models','chosen_members','models_pa','categorical','deduplicate','thin_km','pseudo_absence',
    'background','background_sizes','reference_sampling','aggregation','min_km','max_km',
    'screen','env_filter','env_keep','env_seed','bias_layer','aoa','aoa_options','climate_groups','mask','template','group_diagnostics'];
  const param=(p,key)=>['na_rm','ensemble_na_rm'].includes(key)?p[key]??false:key==='aoa_options'?densityOptions(p.aoa_options):key==='parameters' ? {maxnet_solver:'native',ann_optimizer:'adam',maxnet_features:'auto',...legacyMaxnet,...p.parameters} : p[key];
  for (const key of fields) visit(param(a.p,key),param(b.p,key),key);
  for (const model of list(a.p.models).filter(k=>list(b.p.models).includes(k))) {
    visit(a.data.metrics?.[model]?.effective_settings,b.data.metrics?.[model]?.effective_settings,
      model+'.effective_settings');
  }
  return changes;
}
function scores(data) {
  const values=new Map();
  for (const [model,report] of entries(data.metrics)) {
    const raw=(model==='ensemble'?report?.descriptive_pooled_scores:report?.out_of_fold)?.raw;
    for (const [metric,value] of entries(raw)) {
      if (!Number.isFinite(value)) continue;
      const k=JSON.stringify([model,metric]);
      values.set(k,{model,metric,value});
    }
  }
  return values;
}
function scoreTable(a,b,canCompare) {
  const left=scores(a.data), right=scores(b.data), rows=[];
  for (const key of new Set([...left.keys(),...right.keys()])) {
    const x=left.get(key),y=right.get(key),{model,metric}=x||y;
    const diff=canCompare && x && y ? y.value-x.value : null;
    const format=v=>Number.isFinite(v)?Number(v.toPrecision(7)).toString():'—';
    rows.push([model==='ensemble'?'基础集合':model,metric,format(x?.value),format(y?.value),
      Number.isFinite(diff) && diff>0 ? '+'+format(diff) : format(diff)]);
  }
  if (!rows.length) return message('两次任务均无可读取的折外汇总。请从各自的结果页核对逐折评价表。','warn');
  return html`<h3>折外分数</h3>
    <small>只列原始折外汇总。基础集合为描述性分数。缺失和不可比的差值留为“—”。差值不代表统计显著性。</small>
    ${tabular(['模型','指标','A','B','B − A'],rows)}`;
}
function comparison(a,b) {
  const check=key=>matchDigest(a.data[key],b.data[key]);
  const pairing=check('comparison_sha256'), training=check('training_sha256'), folds=check('calibration_sha256');
  const warnings=[];
  if (pairing!=='相同') warnings.push('样本身份、响应与分折的联合摘要'+pairing);
  if (training==='不同') warnings.push('原观测文件不同');
  if (folds==='不同') warnings.push('训练掩码不同');
  if (!a.p.response || a.p.response!==b.p.response) warnings.push('响应类型不同或缺失');
  if (a.data.records!=null && b.data.records!=null && a.data.records!==b.data.records) warnings.push('样本数不同');
  const rows=[
    ['响应类型',p=>responses[p.response]||p.response],
    ['环境预测变量',p=>variables(p).join('、')],['算法',p=>p.models.join('、')],
    ['随机种子',p=>p.seed],['背景种子',p=>p.pa_seed ?? p.seed],
    ['分折方法',p=>cvNames[p.cv]||p.cv],['折数设置',p=>p.cv==='block'?4:
      ['random','biomod_random','biomod_sample','user','calibration'].includes(p.cv)?null:p.folds],
    ['训练比例',p=>p.cv?.includes('random')?p.training_fraction:null],
    ['背景组 × 验证重复',p=>p.pa_repetitions+' × '+p.cv_repetitions],
    ['分组列',p=>p.cv_group],['网格边长（km）',p=>p.cv_block_km || null],
    ['缓冲距离（km）',p=>p.cv_buffer_km || null],['集合方法',p=>p.ensemble],
    ['环境输入',p=>list(p.layers).join('、')],['观测记录表',p=>p.observations]
  ].map(([label,get])=>[label,printable(get(a.p)),printable(get(b.p))]);
  rows.splice(1,0,['样本记录',a.data.records ?? '—',b.data.records ?? '—']);
  const changes=differences(a,b);
  return html`
    ${warnings.length?message(warnings.join('。')+'。仅并列显示，不计算差值。','warn'):
      message('观测样本、响应与分折的联合摘要一致。仅计算同模型、同指标的描述性差值。','good')}
    <small>观测文件 ${training}　·　训练掩码 ${folds}　·　样本与分折 ${pairing}。相同分区不保证模型参数或环境输入相同。</small>
    <h3>输入与分区</h3>${tabular(['配置','A','B'],rows)}
    <details class="extra" ${changes.length>0 && 'open'}><summary>参数差异 · ${changes.length} 项</summary>
      ${changes.length>0 ? tabular(['字段','A','B'],changes) : html`<small>所列参数未发现差异。实际拟合和调参请查看各任务报告。</small>`}
    </details>
    ${scoreTable(a,b,!warnings.length)}
    <details class="extra"><summary>核对 SHA-256 摘要</summary>
      ${tabular(['对象','A','B'],['comparison_sha256','training_sha256','calibration_sha256'].map(key=>[key,a.data[key],b.data[key]]))}</details>`;
}

export function compareRuns(runs) {
  const available=runs.filter(r=>r.kind==='train' && r.status==='completed');
  const selector=(key,i)=>html`<label>训练 ${key}<select id="compare-${key.toLowerCase()}" required>
    ${available.map(r=>option(r.id,r.name+' · '+date(r.created)+' · '+r.id,available[i]?.id))}</select></label>`;
  const d=dialog('比较训练记录',html`
    ${available.length<2 ? message('需要至少两次已完成的训练运行。仅交叉验证、重组和投影记录不在此列。') :
      html`<div class="fields">${selector('A',1)}${selector('B',0)}</div>`}
    <div id="compare-result" class="stack" aria-live="polite"></div>`,'比较',true);
  const submit=$('[type=submit]',d), result=$('#compare-result',d);
  submit.id='compare-submit';
  $('footer [data-dismiss]',d).textContent='关闭';
  if (available.length<2) { submit.hidden=true; return; }
  let request;
  function reset() {
    request?.abort();
    result.replaceChildren();
    const same=$('#compare-a',d).value===$('#compare-b',d).value;
    $('.inline-error',d).textContent=same?'请选择两次不同的训练。':'';
    submit.disabled=same;
  }
  d.onchange=reset;
  d.onclose=()=>request?.abort();
  $('form',d).onsubmit=async event=>{
    event.preventDefault();
    reset();
    if (submit.disabled) return;
    const abort=request=new AbortController(), signal=abort.signal;
    submit.disabled=true;
    result.textContent='正在读取两次运行的配置和结果…';
    try {
      const pair=await Promise.all(['a','b'].map(async k=>{
        const id=$('#compare-'+k,d).value;
        const [config,data]=await Promise.all(['config','summary'].map(endpoint=>
          api(runPath(id,'/'+endpoint),{signal})));
        return {p:config.project,data};
      }));
      if (!signal.aborted && d.open) paint(result,comparison(...pair));
    } catch(error) {
      if (!signal.aborted) paint(result,message(error.message,'bad'));
    } finally { if (request===abort) submit.disabled=false; }
  };
}

import {$,ask,entries,html,list,message,nameOf,option,pieces,tabular,fmt} from './ui.js';

const defaults={algorithm:'maxnet',fc:['L'],rm:[.5,1],partitions:'randomkfold',kfolds:10,
  orientation:'lat_lon',aggregation:[2],group_column:null,metric_eval:'auc.val.avg'};
const methods={maxnet:'Maxnet', 'maxent.jar':'Java Maxent'};
const partitions={randomkfold:'随机 K 折',block:'地理四分区',jackknife:'留一法',checkerboard1:'单尺度棋盘',
  checkerboard2:'双尺度棋盘',user:'独立分组列',none:'不分区，仅按 AICc'};
const orientations={lat_lon:'纬度 → 经度',lon_lat:'经度 → 纬度',lat_lat:'纬度 → 纬度',lon_lon:'经度 → 经度'};
const metrics={'auc.val.avg':'验证 AUC ↑','auc.diff.avg':'训练与验证 AUC 差 ↓','or.mtp.avg':'最低训练阈值遗漏率 ↓',
  'or.10p.avg':'10% 阈值遗漏率 ↓',AICc:'AICc ↓'};
const settings=p=>{
  const q={...defaults,...p.parameters.maxent_tuning};
  if (q.partitions==='checkerboard') q.partitions=q.aggregation?.length===2?'checkerboard2':'checkerboard1';
  return q;
};
const checker=key=>['checkerboard1','checkerboard2'].includes(key);
const unique=items=>new Set(items).size===items.length;
const capacity=q=>q.algorithm==='maxent.jar'?128:512;

function prerequisite(p,boot) {
  if (!list(boot.models?.[p.response]).includes('MAXENT') || !p.models.includes('MAXENT'))
    return '此选项需要完整版 Java Maxent 和已选中的 MAXENT。';
  if (!['binary','presence'].includes(p.response)) return '仅支持二元响应或出现点与背景。';
  if (p.weights!=='uniform' || p.prevalence!=null) return '请在采样与分折中选择等权，并清空目标出现比例。';
  if (p.categorical.length) return '当前内层选参仅支持连续环境变量。';
  if (p.screen) return '请先关闭折内自动变量筛选。';
  if (p.tune || p.search.MAXENT || p.grid.MAXENT) return '请先移除 MAXENT 单参数与联合网格，并关闭通用调参。';
  return '';
}
function invalid(p,q) {
  if (!Object.hasOwn(methods,q.algorithm)||!Object.hasOwn(partitions,q.partitions)||
      !Object.hasOwn(orientations,q.orientation)||!Object.hasOwn(metrics,q.metric_eval)) return '请核对内层算法、分区或评价指标。';
  if (!list(q.fc).length || !list(q.rm).length || q.fc.length*q.rm.length>16) return '每个外折需 1 至 16 个 FC 与 RM 组合。';
  if (q.fc.some(fc=>typeof fc!=='string'||!fc||!/^L?Q?H?P?T?$/.test(fc)) || !unique(q.fc))
    return '特征类按 LQHPT 顺序填写，组合不可重复。';
  if (q.rm.some(v=>!Number.isFinite(v)||v<.001||v>10000) || !unique(q.rm)) return '正则化倍数需在 0.001 至 10000 之间且不可重复。';
  if (q.partitions==='none' && q.metric_eval!=='AICc') return '不分区时只能选择 AICc。';
  if (q.metric_eval==='AICc' && p.bias_layer) return '使用调查强度图时，不能以内层背景样本计算 AICc。';
  if (!Number.isInteger(q.kfolds)||q.kfolds<2||q.kfolds>100) return '随机 K 折须填 2 至 100 的整数。';
  if (checker(q.partitions) && !p.layers.length) return '棋盘分区需要环境栅格。';
  if (![1,2].includes(list(q.aggregation).length)||q.aggregation.some(v=>!Number.isSafeInteger(v)||v<1)||
      (checker(q.partitions)&&q.aggregation.length!==Number(q.partitions.at(-1)))) return '按棋盘尺度数填写对应数量的正整数。';
  if (q.partitions==='user') {
    const key=String(q.group_column || '').trim().toLowerCase();
    const used=[...p.table_columns,...p.layers.map(v=>nameOf(v).replace(/\.tiff?$/i,'')),p.cv_group,p.calibration_column];
    if (!key || new TextEncoder().encode(key).length>256 || /[\u0000-\u001f]/.test(key) ||
        /^(_|(?:fold\d*|pa\d*|折号|response|presence|presence_absence|occurrencestatus|出现|有无|species|scientificname|物种|weight|权重|x|y|lon|lat|longitude|latitude|经度|纬度|decimallongitude|decimallatitude)$)/.test(key) ||
        used.some(v=>v && String(v).toLowerCase()===key)) return '请单独指定组号列，不能使用外折、响应、预测变量或训练掩码列。';
  } else if (q.group_column!=null) return '独立组号列只用于自定义内层分区。';
  const folds=({randomkfold:q.kfolds,none:0,block:4,checkerboard1:2,checkerboard2:4})[q.partitions];
  if (folds!=null && (folds+1)*q.fc.length*q.rm.length+1>capacity(q))
    return '每个外折最多进行 '+capacity(q)+' 次拟合（含最终重拟合）。请减少组合或折数。';
  return '';
}
export function maxentIssue(p,boot) {
  return p.parameters.maxent_tuning?prerequisite(p,boot)||invalid(p,settings(p)):'';
}
export function maxentTools(s) {
  const p=s.project,active=!!p.parameters.maxent_tuning;
  if (!active && !p.models.includes('MAXENT')) return '';
  const problem=prerequisite(p,s.boot),q=settings(p);
  return html`<div class="stack" id="maxent-inner">
    <div class="row split"><div><b>MAXENT · 折内选参</b>
      <small>${active?methods[q.algorithm]+' · '+partitions[q.partitions]+' · '+metrics[q.metric_eval]:'在各训练折内用 ENMeval 选 FC 与 RM，最终用 Java Maxent 拟合。'}</small></div>
      <div class="row"><button id="maxent-inner-open" type="button" class="utility" data-act="maxent-inner" ${problem&&'disabled'}>
        ${active?'编辑选参':'配置选参…'}</button>
        ${active && html`<button id="maxent-inner-off" type="button" class="link" data-act="maxent-inner-off">关闭</button>`}</div>
    </div>
    ${active && html`<small>FC ${list(q.fc).join('、')} · RM ${list(q.rm).join('、')}</small>`}
    ${problem?message(problem,active?'warn':'info'):active&&invalid(p,q)&&message(invalid(p,q),'warn')}
  </div>`;
}

export function editMaxent(s) {
  const p=s.project,q=settings(p);
  const problem=prerequisite(p,s.boot);
  if (problem) throw new Error(problem);
  const select=(key,name,values)=>html`<label>${name}<select id="maxent-inner-${key}" name="${key}">
    ${entries(values).map(([k,label])=>option(k,label,q[key]))}</select></label>`;
  const input=(key,name,placeholder)=>html`<label>${name}
    <input id="maxent-inner-${key}" name="${key}" required autocomplete="off"
      value="${Array.isArray(q[key])?q[key].join(', '):q[key]}" placeholder="${placeholder}"></label>`;
  return ask('MAXENT · 折内选参',html`
    <small>只在各外折的训练记录上比较候选。内层分数用于选参，外折留出数据用于验证。最终使用 Java Maxent 拟合。</small>
    <div class="fields">${select('algorithm','内层评分器',methods)}${select('metric_eval','选参指标',metrics)}</div>
    <div class="fields">${input('fc','特征类 FC','L, LQ, LQH')}${input('rm','正则化倍数 RM','0.5, 1')}</div>
    <small>按 LQHPT 顺序组合特征，不同候选用逗号分隔。每个训练折最多 16 组候选。</small>
    <div class="fields">${select('partitions','内层分区',partitions)}
      <label>随机折数<input type="number" id="maxent-inner-kfolds" name="kfolds" min="2" max="100" step="1" value="${q.kfolds}" required></label>
      ${select('orientation','分区方向',orientations)}${input('aggregation','棋盘聚合尺度','2 或 2, 2')}
      ${input('group_column','内层组号列','例如 inner_group')}
    </div>
    <small id="maxent-inner-note"></small><small id="maxent-inner-budget" aria-live="polite"></small>
    ${p.bias_layer && message('调查强度抽样不能作为等权背景域，已停用 AICc 和不分区选项。','warn')}`,
    '应用到草稿',data=>{
      const mode=data.get('partitions');
      const next={algorithm:data.get('algorithm'),metric_eval:data.get('metric_eval'),
        fc:pieces(data.get('fc').toUpperCase()),rm:pieces(data.get('rm')).map(Number),
        partitions:mode,kfolds:mode==='randomkfold'?Number(data.get('kfolds')):defaults.kfolds,
        orientation:data.get('orientation')||defaults.orientation,
        aggregation:checker(mode)?pieces(data.get('aggregation')).map(Number):defaults.aggregation,
        group_column:mode==='user'?data.get('group_column').trim():null};
      const issue=invalid(p,next);
      if (issue) throw new Error(issue);
      return next;
    },true,modal=>{
      const el=k=>$('#maxent-inner-'+k,modal),mode=el('partitions'),metric=el('metric_eval');
      let before=mode.value;
      for (const o of mode.options) o.disabled=checker(o.value)&&!p.layers.length || o.value==='none'&&!!p.bias_layer;
      function refresh() {
        const key=mode.value;
        for (const [name,show] of [['kfolds',key==='randomkfold'],['orientation',key==='block'],
          ['aggregation',checker(key)],['group_column',key==='user']]) {
          const field=el(name);
          field.disabled=!show;
          field.parentElement.hidden=!show;
        }
        for (const opt of metric.options) opt.disabled=opt.value==='AICc'?!!p.bias_layer:key==='none';
        if (key==='none' && !p.bias_layer) metric.value='AICc';
        if (checker(key) && key!==before) {
          const values=pieces(el('aggregation').value);
          el('aggregation').value=key==='checkerboard1'?values[0]||'2':(values[0]||'2')+', '+(values[1]||'2');
        }
        before=key;
        el('note').textContent=key==='user'?'组号从 1 开始，自动背景共享组 0。使用独立于外折、响应和预测列的字段。':
          key==='none'?'不分区时只比较 AICc。':checker(key)?'请按尺度数填写对应数量的聚合因子。':'最多 100 个内折。';
        const total=pieces(el('fc').value).length*pieces(el('rm').value).length;
        el('budget').textContent='当前 '+total+' 个组合 · 每个外折最多 '+capacity({algorithm:el('algorithm').value})+' 次拟合（含最终重拟合）。';
        $('.inline-error',modal).textContent='';
      }
      modal.oninput=refresh;
      modal.onchange=refresh;
      refresh();
    });
}

export function maxentSelections(metricsDoc) {
  const rows=list(metricsDoc?.MAXENT?.tuning).map(item=>item.selection)
    .filter(r=>r?.refit==='maxent.jar' && r.winner_id!=null)
    .sort((a,b)=>a.holdout-b.holdout);
  if (!rows.length) return '';
  return html`<details class="panel extra" id="maxent-selections">
    <summary>MAXENT · 折内选择结果 · ${rows.length} 项拟合</summary>
    <div class="stack">
      <small>评分器在各自训练集内选择特征类与正则化倍数。最终模型均由 Java Maxent 拟合，表中内层得分不作为独立验证分数。</small>
      ${tabular(['训练范围','训练记录','内层评分器','内层划分','入选','FC','RM','优化指标','内层得分'],
        rows.map(r=>[r.holdout===0?'全量':'外折 '+r.holdout,fmt(r.n_train),methods[r.algorithm]||r.algorithm,
          (partitions[r.partitions]||r.partitions)+(r.inner_folds?' · '+r.inner_folds:''),'#'+r.winner_id,r.fc,r.rm,
          metrics[r.metric]||r.metric,Number.isFinite(r.score)?Number(r.score.toPrecision(7)):'—']))}
    </div></details>`;
}

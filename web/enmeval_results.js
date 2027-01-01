import {$,html,paint,entries,list,fmt,option,tabular,message} from './ui.js';
import {algorithms,partitions,criteria} from './enmeval.js';
import {similarityMarkup,mountSimilarity} from './enmeval_figures.js';

const fields={auc_val:'验证 AUC',auc_diff:'AUC 差',or_10p:'10% 遗漏率',or_mtp:'最低训练阈值遗漏率',
  cbi_val:'验证 CBI',aicc:'AICc',delta_aicc:'ΔAICc',weight:'AICc 权重',ncoef:'参数数目',
  auc_train:'训练 AUC',cbi_train:'训练 CBI'};
const foldFields=['auc_val','auc_diff','or_10p','or_mtp','cbi_val'];
const states={ok:'完成',partial:'部分可用',failed:'失败'};
const value=(record,key)=>foldFields.includes(key)?record?.[key]?.avg:record?.[key];
const show=n=>Number.isFinite(n)?Number(n.toPrecision(6)).toString():'—';
const parameters=r=>r.fc?'FC '+r.fc+' · RM '+show(r.rm):'尾部 '+list(r.tails).join(', ');
const describe=item=>typeof item==='string'?item:item?.message||JSON.stringify(item);
function rowsFor(source) {return list(source?.candidates).slice().sort((a,b)=>a.id-b.id);}
function foldCell(stats) {
  if (!stats) return '—';
  return html`${show(stats.avg)}<small>SD ${show(stats.sd)} · ${stats.valid??0}/${stats.n??'—'}</small>`;
}
function candidateTable(rows,best,marked,metric) {
  if (!rows.length) return message('没有符合当前条件的候选。');
  const cell=(r,k)=>foldFields.includes(k)?foldCell(r[k]):show(r[k]);
  const remaining=Object.keys(fields).filter(key=>key!==metric);
  return tabular(['比较','候选',fields[metric],'排名','设置','状态',...remaining.map(k=>fields[k])],rows.map(r=>[
    html`<input type="checkbox" aria-label="标记候选 ${r.id}" data-enm-mark="${r.id}" ${marked.has(r.id)&&'checked'}>`,
    html`<b>#${r.id}</b>${r.id===best&&html`<small>入选</small>`}`,cell(r,metric),r.rank??'—',parameters(r),
    html`${states[r.status]||r.status}${[r.error,r.aicc_note,r.cbi_note].filter(Boolean).map(note=>html`<small>${describe(note)}</small>`)}`,
    ...remaining.map(k=>cell(r,k))
  ]));
}
function metricPlot(rows,key,best,width) {
  const points=rows.filter(r=>r.status!=='failed' && Number.isFinite(value(r,key))).sort((a,b)=>a.id-b.id);
  if (!points.length) return message('所选指标没有有效值，请选择其他指标。');
  const sd=r=>Number.isFinite(r[key]?.sd)&&r[key].sd>=0?r[key].sd:0;
  const low=Math.min(...points.map(r=>value(r,key)-sd(r)));
  const high=Math.max(...points.map(r=>value(r,key)+sd(r)));
  const w=Math.min(730,Math.max(width,272));
  const x=i=>points.length===1?(w+60)/2:86+i*(w-112)/(points.length-1);
  const step=Math.ceil(points.length/Math.max(3,Math.floor((w-112)/32)));
  const winner=points.findIndex(r=>r.id===best);
  const labeled=i=>i===winner || i%step===0 && (winner<0 || Math.abs(x(i)-x(winner))>23);
  const y=v=>high===low?120:210-(v-low)*172/(high-low);
  const ticks=high===low?[low]:[0,1,2,3,4].map(i=>low+(high-low)*i/4);
  return html`<svg role="img" aria-label="按候选编号比较${fields[key]}" viewBox="0 0 ${w} 273">
    <text x="86" y="17">${fields[key]}</text>
    ${ticks.map(v=>html`<line x1="86" x2="${w-26}" y1="${y(v)}" y2="${y(v)}"></line>
      <text x="75" y="${y(v)+4}" text-anchor="end">${show(v)}</text>`)}
    ${points.map((r,i)=>{
      const v=value(r,key),cx=x(i);
      return html`<g class="${r.id===best?'enm-best':'enm-dot'}">
        <title>候选 #${r.id} · ${parameters(r)} · ${fields[key]} ${show(v)}</title>
        ${sd(r)>0 && html`<line x1="${cx}" x2="${cx}" y1="${y(v+sd(r))}" y2="${y(v-sd(r))}"></line>`}
        <circle cx="${cx}" cy="${y(v)}" r="${r.id===best?5:3.7}"></circle>
        ${labeled(i)&&html`<text x="${cx}" y="232" text-anchor="middle">${r.id}</text>`}
      </g>`;
    })}
    <text x="${(w+60)/2}" y="260" text-anchor="middle">候选编号</text></svg>
    <small>显示 ${points.length} / ${rows.length} 个候选。橙色为本次入选项，隐藏无效指标。${foldFields.includes(key)&&'点为有效折均值，竖线为均值上下一个标准差。'}</small>`;
}

function controls(files,items) {
  return items.map(([file,name,id,action='table'])=>{
    const index=files.findIndex(f=>f.path===file);
    return index<0?'':html`<button type="button" class="utility" id="${id}" data-act="${action}" data-index="${index}">${name}</button>`;
  });
}
function nullReport(n) {
  if (!n?.iterations) return '';
  return html`<section class="panel stack" id="enm-null-summary"><h2>零模型检验</h2>
    <small>${n.candidate!=null?'候选 #'+n.candidate:'未指定有效候选'} · 完成 ${n.completed} / ${n.iterations} 次。请按指标核对有效重复数。</small>
    ${n.status!=='ok' && message(({incomplete_candidate:'指定候选未完成全部分折。',no_valid_candidate:'缺少可用候选。',partial:'部分重复未完成。'})[n.status]||n.status,'warn')}
    <small>采用单侧正态尾概率。多分区时，主检验按各重复折内标准差的离散程度标准化。另列以重复均值的标准差为分母的 Z 和 P 值。</small>
    ${tabular(['指标','零分布均值','零分布 SD','Z 分数','P 值','重复均值 SD','均值口径 Z','均值口径 P','有效 / 总数','状态'],
      entries(n.metrics).map(([k,v])=>[k,...['null_mean','null_sd','zscore','pvalue','mean_sd','mean_zscore','mean_pvalue']
        .map(key=>show(v[key])),(v.valid??'—')+' / '+(v.n??'—'),v.status]))}</section>`;
}

function sceneTable(o) {
  return html`${entries(o.maps?.scenes).length>0 && html`<details class="extra"><summary>预测情景与有效范围</summary>
      ${tabular(['情景','输入','有效像元 / 表格行','输出数量','预测尺度'],entries(o.maps.scenes).map(([key,v])=>
        [key,v.kind==='raster'?'栅格':'表格',v.kind==='raster'?fmt(v.valid_pixels)+' / '+fmt(v.total_pixels):fmt(v.rows),
          list(v.outputs).length,o.algorithm==='bioclim'?'BIOCLIM':v.prediction_type]))}
      ${list(o.maps.mess_variables).length>0 && html`<small>MESS 变量 · ${o.maps.mess_variables.join('、')}。负值表示至少一个变量超出参照范围。</small>`}
    </details>`}`;
}

export function enmSummary(data,files) {
  const o=data?.enmeval;
  if (o?.replay) return html`<section class="panel stack" id="enm-replay-summary">
    <h2>ENMeval 归档投影 · ${algorithms[o.algorithm] || o.algorithm}</h2>
    <p>${list(o.models).length} 个已保存的全量模型 · ${list(o.models).join('、')}</p>
    <small>变量 · ${list(o.variables).join('、')}</small>
    ${message('沿用原拟合的预测尺度与限幅。本次只做环境投影，无新增训练和评估成绩。')}
    ${list(o.warnings).map(item=>message(describe(item),'warn'))}
    ${sceneTable(o)}
  </section>`;
  if (!o || !Array.isArray(o.candidates)) return message('未取得 ENMeval 摘要，请检查运行信息和结果文件。','warn');
  const rows=rowsFor(o),best=rows.find(r=>r.id===o.best);
  const first=rows.some(r=>Number.isFinite(value(r,'auc_val')))?'auc_val':
    Object.keys(fields).find(k=>rows.some(r=>Number.isFinite(value(r,k)))) || 'auc_train';
  const independent=o.validation_source==='independent_groups' || o.partitions==='user' && o.testing>0;
  const counts=[['发生点',o.occurrences],['背景点',o.background],[independent?'独立分组验证':'独立测试',o.testing],['验证分区',o.folds],['候选数',rows.length]];
  const failed=rows.filter(r=>r.status==='failed').length, partial=rows.filter(r=>r.status==='partial').length;
  const raw=controls(files,[['results.csv','候选原表','enm-csv'],['results_partitions.csv','逐折结果','enm-folds'],
    ['heldout.csv','留出预测','enm-heldout'],['groups.csv','分区点图','enm-point-map','enm-points'],
    ['groups.csv','分区归属','enm-groups'],['env_similarity.csv','分区相似性原表','enm-sim-raw'],
    ['excluded.csv','排除记录','enm-excluded'],['environment.csv','环境变量','enm-environment'],
    ['null_iterations.csv','零模型逐次结果','enm-null-iterations'],['null_partitions.csv','零模型逐折结果','enm-null-partitions'],
    ['coefficients.csv','模型系数','enm-coefficients'],['importance.csv','变量重要性','enm-importance','plot'],
    ['curves.csv','响应曲线','enm-curves','plot'],['overlap.csv','重叠度','enm-overlap'],
    ['rmm.json','研究记录（RMM）','enm-rmm','download']].filter(([file])=>
      !(file==='coefficients.csv'&&o.algorithm==='bioclim') && !(file==='importance.csv'&&o.algorithm!=='maxent.jar')));
  return html`<section class="panel stack" id="enm-summary">
    <div class="row split"><h2>ENMeval · ${algorithms[o.algorithm]||o.algorithm}</h2>
      <span>${partitions[o.partitions]||o.partitions}</span></div>
    <div class="numbers">${counts.map(([name,n])=>html`<div><small>${name}</small><strong>${fmt(n)}</strong></div>`)}</div>
    ${best?html`<p><b>入选候选 #${best.id}</b>　${parameters(best)}　·　按 ${criteria[o.rank_by]||o.rank_by} 排序</p>`:
      message('此运行没有可确认的入选候选，请检查状态和有效分区。','warn')}
    ${(failed>0 || partial>0) && message('部分可用 '+partial+' 项，失败 '+failed+' 项。请检查各候选和分区记录。','warn')}
    ${list(o.warnings).map(item=>message(describe(item),'warn'))}
    ${o.execution?.worker_limit!=null && html`<small>候选并行上限 · 申请 ${o.execution.requested}，执行上限 ${o.execution.worker_limit}。${o.nulls?.iterations>0 && o.execution.null_stream==='sequential' && '零模型重复按顺序执行。'}</small>`}
    <small>排除记录 ${fmt(o.excluded)} 条。AICc 计算域 · ${({none:'不计算',background:'背景样本',raster:'环境栅格'})[o.aicc_domain] || o.aicc_domain || '未提供'}。</small>
    ${independent && message('独立验证表按 fold 组号参与逐组评价。分区点图将这些记录与训练发生点、背景点分开标记。')}
    <div class="row">${raw}</div>
    ${files.some(v=>v.path==='rmm.json') && html`<small>研究记录（RMM）标明背景来源类型。迁移包以相对路径还原输入，分享前请核对用户备注和数据授权。</small>`}
    ${sceneTable(o)}
  </section>
  <section class="panel stack" id="enm-comparison">
    <div class="row split"><h2>候选比较</h2>
      <label class="check"><input id="enm-only-marked" type="checkbox">只比较标记的候选</label>
    </div>
    <div class="fields">
      <label>图中指标<select id="enm-plot-metric">${entries(fields).map(([k,v])=>option(k,v,first))}</select></label>
      <label>原表显示顺序<select id="enm-sort">
        <option value="rank">入选排名</option><option value="id">候选编号</option>
        <option value="high">图中指标从大到小</option><option value="low">图中指标从小到大</option>
      </select></label>
    </div>
    <div class="chart-scroll" id="enm-plot" role="region" aria-label="候选比较图" tabindex="0"></div>
    <div id="enm-candidate-table"></div>
    ${o.algorithm!=='bioclim' && o.aicc_domain!=='none' && html`<small>AICc 权重涵盖所有可计算的全量模型。只有完成全部所需分折的候选可以入选。</small>`}
    <small>比较不会改变原始排名。SD 表示标准差，后列有效折数与总折数。缺失值显示为“—”。训练表现和用于选模的分区得分都不能替代独立验证。</small>
  </section>${similarityMarkup(o.env_similarity)}${nullReport(o.nulls)}`;
}

export function mountEnmSummary(data) {
  const box=$('#enm-comparison'),o=data?.enmeval;
  if (!box || !o) return;
  const marked=new Set(),table=$('#enm-candidate-table',box),plot=$('#enm-plot',box);
  const restore=mountSimilarity(o.env_similarity);
  let lastWidth,redraw;
  function draw() {
    const mode=$('#enm-sort',box).value,field=$('#enm-plot-metric',box).value;
    const rows=rowsFor(o).filter(r=>!$('#enm-only-marked',box).checked || marked.has(r.id));
    const old=$('.table-scroll',table);
    const get=r=>mode==='rank'||mode==='id'?r[mode]:value(r,field);
    rows.sort((a,b)=>{
      const x=get(a),y=get(b);
      if (!Number.isFinite(x)||!Number.isFinite(y)) return Number.isFinite(x)?-1:Number.isFinite(y)?1:0;
      return (mode==='high'?-1:1)*(x-y);
    });
    redraw=()=>{
      lastWidth=plot.clientWidth;
      paint(plot,metricPlot(rows,field,o.best,lastWidth));
    };
    redraw();
    paint(table,candidateTable(rows,o.best,marked,field));
    const next=$('.table-scroll',table);
    if (old && next) {next.scrollLeft=old.scrollLeft; next.scrollTop=old.scrollTop;}
  }
  box.onchange=e=>{
    const id=e.target.dataset.enmMark;
    if (id!=null) {
      if (e.target.checked) marked.add(Number(id)); else marked.delete(Number(id));
    }
    draw();
    if (id!=null) {
      const next=$('[data-enm-mark="'+Number(id)+'"]',table) || $('#enm-only-marked',box);
      next.focus({preventScroll:true});
    }
  };
  draw();
  const observer=new ResizeObserver(()=>{if (plot.clientWidth!==lastWidth) redraw();});
  observer.observe(plot);
  return ()=>{observer.disconnect();restore?.();};
}

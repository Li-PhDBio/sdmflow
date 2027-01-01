import {api, query, runPath, download} from './api.js';
import {$, html, icon, list, date, fmt, option, entries, bytes, nameOf, stateBadge, kindText, active, message,
  tabular, paint, dialog, shortId} from './ui.js';
import {mapMarkup} from './map.js';
import {modelCatalog,glmSelection} from './model_catalog.js';
import {maxentSelections} from './maxent_tuning.js';
import {biomodSummary} from './biomod_results.js';
import {enmSummary} from './enmeval_results.js';
import {hasGlmnet,solverReport} from './solvers.js';
import {cvNames} from './forms.js';

export function runRows(runs) {
  if (!runs.length) return html`<p class="empty">暂无任务。提交核查或建模后，可在这里查看进度。</p>`;
  return html`<div class="rows">${runs.map(r=>html`<button class="record" data-act="run" data-id="${r.id}">
    <span class="record-icon">${icon(r.kind==='prepare'?'sampling':r.kind==='train'?'models':['enmeval','biomod'].includes(r.kind)?r.kind:'projection')}</span>
    <span class="description"><b>${r.name}</b><small title="${r.id}">${kindText[r.kind] || r.kind} · ${date(r.created)} · ${shortId(r.id)}</small></span>
    ${stateBadge(r.status)} ${icon('next')}</button>`)}</div>`;
}
export function projectRows(projects) {
  return projects.length ? html`<div class="rows">
    ${projects.map(project=>html`<button class="record" data-act="open" data-id="${project.id}">
      <span class="record-icon">${icon('projects')}</span>
      <span class="description"><b>${project.name}</b><small title="${project.id}">${date(project.created)} · ${shortId(project.id)}</small></span>
      ${icon('next')}</button>`)}</div>` : html`<p class="empty">暂无已保存版本。新建工程后，可在顶栏保存当前设置。</p>`;
}

function metricTables(metrics,validationOnly=false) {
  const groups = [
    ['折外汇总','out_of_fold'],['校准集','calibration'],['独立评估集','evaluation']
  ];
  return (validationOnly ? groups.slice(0,1) : groups).map(([title,key]) => {
    const rows = entries(metrics).map(([name,fit]) => {
      const record = name==='ensemble' && key==='out_of_fold'?fit?.descriptive_pooled_scores:fit?.[key];
      return [name,record?.raw];
    }).filter(([,raw])=>raw && entries(raw).length);
    if (!rows.length) return '';
    const columns = [...new Set(rows.flatMap(([,m])=>Object.keys(m)))];
    columns.sort((a,b)=>rank(a)-rank(b));
    function rank(k) { return ({AUCroc:1,TSS:2,KAPPA:3,RMSE:1,MAE:2,Accuracy:1,F1:2})[k] ?? 10; }
    return html`<h3>${title}</h3>${tabular(['模型',...columns],rows.map(([name,m])=>[
      name==='ensemble'?'基础集合':name,...columns.map(c=>Number.isFinite(m[c])?m[c].toFixed(4):'—')]))}`;
  });
}

function productGroups(products) {
  const groups=list(products).filter(g=>g.requested>0 || list(g.unavailable).length);
  if (!groups.length) return '';
  const reasons={
    missing_member_calibration:'归档缺少该成员的训练标定记录',
    no_common_training_rows:'成员间没有共同训练行',
    single_class:'训练数据只有一个类别',
    undefined_optimum:'指标未定义或无法确定有效截断值'
  };
  return html`<section class="panel stack" id="products"><h2>阈值产品</h2>
    <small>每组列出单个情景的配置项数。所有情景复用同一组训练截断值，数量不按情景数累加。</small>
    ${groups.map(g=>{
      const skipped=list(g.unavailable);
      const group=g.group==='base'?'基础模型':g.group;
      const heading=html`<b>${group}</b> · ${fmt(g.scenarios)} 个情景
        <span>生成 ${fmt(g.generated)} / ${fmt(g.requested)} 项阈值产品，${fmt(skipped.length)} 项不可用</span>`;
      return skipped.length ? html`<details class="extra product-row"><summary>${heading}</summary>
        ${tabular(['成员','指标','输出类型','未生成原因'],skipped.map(row=>[
          row.target==='ensemble'?'集合模型':row.target,row.metric,
          row.kind==='binary'?'二值':row.kind==='filtered'?'过滤':row.kind,reasons[row.reason] || row.reason]))}
      </details>` : html`<div class="product-row">${heading}</div>`;
    })}</section>`;
}

function thresholdTable(t) {
  const rows = [];
  for (const [key,item] of [['基础集合',t?.ensemble],...entries(t?.members)]) {
    for (const [metric,result] of entries(item?.metrics)) {
      if (Number.isFinite(result?.cutoff)) rows.push([key,metric,result.cutoff,item.n,item.source]);
    }
  }
  return rows.length ? html`<details class="panel extra"><summary>训练截断值 · ${rows.length} 项</summary>
    ${tabular(['对象','指标','截断值','训练行','来源'],rows)}</details>` : '';
}

export function resultHeader(r) {
  return html`<section class="panel stack">
    <div class="row split"><h2>${r.name}</h2>${stateBadge(r.status)}</div>
    <small title="${r.id}">${kindText[r.kind]} · ${date(r.created)} · ${shortId(r.id)}</small>
    ${r.message && message((r.error_code ? r.error_code+' · ' : '')+r.message,r.status==='failed'?'bad':'info')}
    <div class="row">
      <button data-act="config" data-id="${r.id}" class="utility">${r.kind==='enmeval'?'复用 ENMeval 配置':r.kind==='biomod'?'复用工具设置':'打开任务配置'}</button>
      ${r.kind==='train' && r.status==='completed' && html`<button class="utility" data-act="reuse" data-id="${r.id}">用此模型投影</button>`}
      ${r.kind==='enmeval' && r.status==='completed' && html`<button id="enm-reuse" class="utility" data-act="reuse" data-id="${r.id}">用已保存模型投影</button>`}
      ${r.status==='completed' && ['train','prepare','enmeval'].includes(r.kind) && html`<button id="portable" class="utility" data-act="portable" data-id="${r.id}">导出可迁移工程</button>`}
      ${r.status==='completed' && r.kind!=='biomod' && html`<button id="stages-open" class="utility" data-act="stages" data-id="${r.id}">按阶段导出</button>`}
      ${r.status==='completed' && ['validate','train'].includes(r.kind) && html`<button id="candidate-open" class="utility" data-act="candidates" data-id="${r.id}">管理候选</button>`}
      ${r.status==='completed' && html`<button class="utility" data-act="archive" data-id="${r.id}">${icon('download')} 下载结果包</button>`}
      ${active(r) && r.status!=='cancelling' && html`<button class="danger utility" data-act="cancel" data-id="${r.id}">取消此任务</button>`}
    </div></section>`;
}
function designTable(cv,validationOnly) {
  if (!cv?.strategy) return '';
  const exclusion=cv.user_exclusions>0?(cv.buffer_km>0?'掩码或缓冲排除':'掩码排除'):
    cv.buffer_km>0?'缓冲排除':'分折排除';
  const rows=[
    ['验证策略',cvNames[cv.strategy] || cv.strategy],
    cv.group_column && ['分组列',cv.group_column],
    cv.block_km>0 && ['分块边长',cv.block_km+' km'],
    cv.buffer_km>0 && ['缓冲距离',cv.buffer_km+' km'],
    [exclusion,fmt(cv.excluded_rows)+' 条'],[validationOnly?'保留记录':'全量拟合可用',fmt(cv.full_fit_rows)+' 条']
  ].filter(Boolean);
  return html`<section class="panel stack" id="cv-design"><h2>分折设计</h2>
    <dl class="properties">${rows.map(([k,v])=>html`<div><dt>${k}</dt><dd>${v}</dd></div>`)}</dl>
    ${list(cv.fold_counts).length>0 && tabular(['折号','训练记录','验证记录',exclusion],
      cv.fold_counts.map(row=>[row.fold,row.training,row.validation,row.excluded]))}
    ${cv.buffer_scope==='per_outer_fold' && html`<small>缓冲排除按折生效，NA 表示该折未参与拟合。各记录仍保留自己所属折的验证身份。</small>`}
    <small>${(!validationOnly || cv.user_exclusions>0) && cv.scope_note} 各行用途见 cv_roles.csv。</small></section>`;
}
function supportTable(aoa) {
  if (!Number.isFinite(aoa?.threshold)) return '';
  // Resolve the rule from this run only, never from a later draft or the reference setting.
  const density=aoa.density ?? aoa.options?.density;
  const rule=aoa.lpd_boundary ?? aoa.options?.lpd_boundary ??
    (/<=|closed DI radius/i.test(aoa.lpd_rule || '')?'inclusive':null);
  const boundary=rule==='inclusive'?'包含边界（距离 ≤ 半径）':
    rule==='strict'?'严格小于（距离 < 半径，CAST 参考）':'本次结果未标明边界规则';
  return html`<section class="panel stack" id="aoa-summary">
    <h2>模型适用范围（AOA）</h2>
    <p>环境相异度指数（DI）不大于 ${Number(aoa.threshold.toPrecision(7))} 时判为范围内。</p>
    <small>用于标定的验证记录 ${fmt(aoa.n_validation)} 条，训练数据 ${fmt(aoa.n_train)} 条。范围内占比按有效像元或有效表格行计算。</small>
    ${tabular(['情景','单位','范围内','范围外','缺失','范围内占比'],
      entries(aoa.scenarios).map(([key,v])=>[key,v.format==='geotiff'?'像元':'记录',fmt(v.inside),
        fmt(v.outside),fmt(v.missing),v.fraction_inside==null?'—':(100*v.fraction_inside).toFixed(2)+'%']))}
    ${aoa.normalization && html`<small>均距标准化 · ${aoa.normalization.method==='all_pairs'?'使用全部样本对':'抽样估计'}
      （${fmt(aoa.normalization.sample_size)} / ${fmt(aoa.normalization.total_pairs)} 对）。
      ${aoa.normalization.method!=='all_pairs' && html`抽样种子 ${aoa.normalization.seed??'—'}。均距估计标准误
        ${Number.isFinite(aoa.normalization.standard_error)?Number(aoa.normalization.standard_error.toPrecision(5)):'—'}。最近邻距离仍精确计算。`}</small>`}
    ${entries(aoa.scenarios).some(([,v])=>v.outside_univariate!=null) && html`<details class="extra">
      <summary>单变量范围${density?'与局部密度':''}</summary>
      ${tabular(['情景','超出单变量边界','均在边界内但在 AOA 外',...(density?['平均 LPD','最大 LPD']:[])],
        entries(aoa.scenarios).map(([key,v])=>[key,fmt(v.outside_univariate),
          fmt(v.outside_within_variable_ranges),...(density?[fmt(v.lpd_mean),fmt(v.lpd_max)]:[])]))}
      <small>两项计数分别描述单个变量超出训练范围，以及变量组合在单变量范围内但缺少联合环境支持的情况。</small>
    </details>`}
    ${density && html`<small id="lpd-result">局部样本密度（LPD）按标准化环境空间内的训练记录数计算。半径 ${aoa.lpd_radius??'—'}，${boundary}。</small>`}
    ${aoa.options?.encode_factors && html`<small>启用分类编码，共 ${fmt(aoa.encoded_columns?.length)} 列。</small>`}
    <small>AOA 的 1 表示模型适用范围内，0 表示范围外。无数据单独保留。该诊断描述环境支持度，不能直接解释为适生性。</small></section>`;
}

function shortcut(files,name,label,id,maxent=false) {
    const found=[];
    files.forEach(({path},index)=>{
      if ((path===name || path.endsWith('/'+name)) && path.split('/').includes('maxent_tuning')===maxent)
        found.push({path,index});
    });
    if (!found.length) return '';
    return html`<div class="row">
      ${found.length>1 && html`<select aria-label="${label}所在分组" id="${id}-file">
        ${found.map(v=>option(v.index,v.path,found[0].index))}</select>`}
      <button id="${id}" class="utility" data-act="check-table" data-index="${found[0].index}">预览${label}</button></div>`;
}

function auditTables(files) {
  const controls=[
    ['variable_selection.csv','折内变量筛选','preview-selection'],
    ['candidates.csv','MAXNET 候选','preview-candidates'],
    ['ensemble_policy.csv','集合规则与权重','preview-policy'],
    ['projection/ensemble_differences.csv','正式与参考差异','preview-differences'],
    ['uncertainty/components.csv','气候不确定性','preview-components'],
    ['bias.csv','调查强度抽样','preview-bias'],
    ['environment_bins.csv','环境分箱记录','preview-bins'],
    ['cv_roles.csv','逐折样本用途','preview-roles'],
    ['pooled_oof.csv','合并留出预测','preview-pooled-oof'],
    ['pooled_oof_members.csv','留出成员与系数','preview-pooled-members'],
    ['pooled_oof_importance.csv','留出置换重要性','preview-pooled-importance'],
    ['excluded_environment.csv','缺失变量排除记录','preview-excluded-environment'],
    ['reference_scores.csv','参考口径评分','preview-reference-scores'],
    ['candidates.csv','MAXENT 折内候选','preview-maxent-candidates',true],
    ['inner_groups.csv','MAXENT 内层分组','preview-maxent-groups',true],
    ['folds.csv','MAXENT 内折评分','preview-maxent-folds',true]
  ].map(args=>shortcut(files,...args));
  if (!controls.some(Boolean)) return '';
  return html`<section class="panel stack" id="method-audit"><h2>方法核对</h2>
    <div class="audit-links">${controls}</div>
    ${controls[0] && html`<small>筛选结果按拟合分别记录。RUN 对应各折训练集，allRun 仅在有全量拟合时出现。分类变量保留。</small>`}
    ${controls[13] && html`<small>MAXENT 的 RUN0 表示全量拟合，其他编号对应外折。只在各自的训练集上比较 FC 与 RM，最终交给 Java Maxent 拟合。</small>`}
    ${controls[1] && html`<small>候选表来自各外层训练集。内层评分用于选择参数，不能作为独立验证结果。</small>`}
    ${(controls[2] || controls[3]) && html`<small>EMca 按各成员投票截断值汇总，EMwmean 按实际贡献成员的权重计算。成员筛选、投票截断与最终制图阈值分别记录。参考图层与差异表仅供核对，不能替代正式预测。</small>`}
    ${controls[12] && html`<small>参考评分按千分位尺度核算，以共同训练行标定阈值。与正式集合结果分开报告。</small>`}
    ${controls[8] && html`<small>合并留出评估按源记录和像元汇总，只使用未参加该样本训练的成员。若曾以验证得分筛选模型，此处不能充作独立外部评估。</small>`}
    ${controls[5] && html`<small>调查强度是背景抽样的相对权重。只使用正权重像元且不重复抽取。详情见 bias.json。</small>`}
    ${controls[4] && html`<small>气候模式、单模型及交互项份额按共同有效区域的面积加权方差之比计算。零方差像元的份额为 NoData。分解只描述所选组合，不推断因果。</small>`}
  </section>`;
}

function checkDetails(data,files) {
  const jobs=list(data.checks);
  const buttons=[shortcut(files,'predictor_summary.csv','预测变量摘要','preview-predictors'),
    shortcut(files,'predictor_correlations.csv','变量相关性','preview-correlations')];
  return html`
    ${jobs.length>0 && tabular(['任务','验证策略','折数','样本记录','留出','独立评估','核查状态'],
      jobs.map(j=>[j.name,cvNames[j.cv] || j.cv,j.folds,j.n,j.held_out,j.evaluation,
        j.validation_issue || (j.validation_issue===null?'通过':'见报告')]))}
    ${jobs.length>1 && html`<small>各组可能共用样本，请勿把重复组数量相加作为独立样本数。</small>`}
    ${buttons.some(Boolean) && html`<div class="stack">
      <h3>逐折训练集诊断</h3>
      <small>仅使用各折训练记录。分类变量或常量等不适用的统计保留空值，原因见 status 列。空值不代表零。</small>
      <div class="row">${buttons}</div></div>`}`;
}
function batchDetails(data) {
  const runs=list(data.batch), task=data.execution;
  if (!runs.length && !task?.jobs) return '';
  return html`<section class="panel stack">
    <h2>${runs.length?'重复任务':'任务执行'}</h2>
    ${runs.length>0 && tabular(['任务','背景组','验证重复','种子','背景种子','算法'],
      runs.map(r=>[r.directory,r.pa,r.cv,r.seed,r.background_seed,list(r.models).join('、')]))}
    ${task?.jobs && html`<small>拟合任务 ${task.jobs} 个　·　并行上限 ${task.worker_limit}　·　并行峰值 ${task.peak_active}</small>`}
  </section>`;
}

function rangeLinks(files) {
  const targets=[['projection/ranges.csv','范围变化表','ranges-preview'],['projection/centroids.csv','适生区质心位移表','centroids-preview']];
  const buttons=targets.map(([path,name,id])=>{
    const i=files.findIndex(file=>file.path===path);
    return i<0?'':html`<button id="${id}" data-act="table" data-index="${i}" class="utility">${name}</button>`;
  });
  if (!buttons.some(Boolean)) return '';
  return html`<div class="stack"><div class="row">${buttons}</div>
    ${buttons[1] && html`<small>质心位移以千米计，初始方位角从真北顺时针计算。只统计共同有效区域内的二元或非零占据。两端重合时距离为 0，方位角留空。其他空值请查阅状态列。</small>`}
  </div>`;
}
function validationSummary(meta) {
  if (!meta || meta.full_refit!==false) return message('验证摘要尚不可用，请核对本次输出清单。','warn');
  const rows=[
    ['样本记录',meta.records],['留出记录',meta.held_out],['仅训练',meta.training_only],
    ['独立评估表',meta.evaluation_rows],['验证折数',meta.folds],['折拟合次数',meta.fits],
    ['复用折拟合',meta.reused_folds],['调度任务',meta.execution?.jobs],
    ['并行上限',meta.execution?.worker_limit],['并行峰值',meta.execution?.peak_active]
  ];
  return html`<section class="panel stack" id="validation-summary">
    <h2>交叉验证结果</h2>
    ${meta.species && html`<small>物种 · ${meta.species}</small>`}
    <p>本次只拟合各验证折的训练数据，未重拟合全量模型。输出可用于核对折外表现，不生成地图或可重投影的基础集合。</p>
    ${list(meta.algorithms).length>0 && html`<small>算法 · ${meta.algorithms.join('、')}</small>`}
    <dl class="properties">${rows.filter(([,v])=>Number.isFinite(v)).map(([title,value])=>html`
      <div><dt>${title}</dt><dd>${fmt(value)}</dd></div>`)}</dl></section>`;
}
function warningPanel(warnings,files,metrics) {
  if (!warnings.length) return '';
  const limits=warnings.filter(v=>v?.status==='iteration_limit');
  const unknown=warnings.filter(v=>v?.status==='legacy_unknown');
  const boundaries=warnings.filter(v=>v?.status==='boundary_fit');
  const other=warnings.filter(v=>!['iteration_limit','legacy_unknown','boundary_fit'].includes(v?.status));
  const diagnostics=[...limits,...boundaries,...unknown];
  const label={iteration_limit:'达到迭代上限',boundary_fit:'已收敛，需核对极端值',legacy_unknown:'记录不完整'};
  const index=files.findIndex(f=>f.path==='convergence_warnings.csv');
  const cell=value=>value==null || value==='' ? '—' : value;
  return html`<section class="panel stack" id="convergence-warnings" aria-label="运行提示">
    <h2>${boundaries.length?'模型拟合提示':diagnostics.length?'MAXNET 收敛提示':'运行提示'}</h2>
    ${boundaries.length>0 && message('MARS 有 '+fmt(boundaries.length)+' 项拟合的原生 IRLS 已收敛，但部分训练记录的 logit 绝对值超过 30，可能出现分离或饱和。请核对极端预测。','warn')}
    ${limits.length>0 && message('MAXNET 有 '+fmt(limits.length)+' 项拟合达到迭代上限，未满足停止判据。请核对成员和折号。'+(hasGlmnet(metrics)?'请检查 glmnet 路径的扫描记录。':'原生求解器可在“算法参数与响应曲线”中选择“收敛复查”，再手动训练。'),'warn')}
    ${unknown.length>0 && message(fmt(unknown.length)+' 项旧记录缺少完整诊断，无法确认是否收敛。','warn')}
    ${other.map(item=>message(typeof item==='string'?item:item?.message || JSON.stringify(item),'warn'))}
    ${diagnostics.length>0 && html`<details class="extra">
      <summary>查看模型与折号 · ${fmt(diagnostics.length)} 项</summary>
      ${tabular(['任务','成员 / 折号','状态','求解器',...(boundaries.length?['边界行 / 训练行']:[]),'迭代次数','上限','末步变化','停止判据'],
        diagnostics.slice(0,100).map(v=>[cell(v.run),cell(v.member),label[v.status],cell(v.solver),
          ...(boundaries.length?[v.status==='boundary_fit'?fmt(v.boundary_rows)+' / '+fmt(v.training_rows):'—']:[]),
          cell(v.iterations),cell(v.limit),cell(v.final_change),cell(v.tolerance)]))}
      ${diagnostics.length>100 && html`<small>显示前 100 项，全部记录请查阅原始表。</small>`}
    </details>`}
    ${index>=0 && html`<div><button class="link" data-act="table" data-index="${index}">查看原始收敛记录</button></div>`}
  </section>`;
}

export function summaryMarkup(r,data) {
  const problems=list(data.issues);
  const warnings=list(data.warnings);
  const files=list(data.files);
  if (r.kind==='biomod') return html`${biomodSummary(data.biomod,files)}
    ${problems.map(v=>message(typeof v==='string'?v:JSON.stringify(v),'warn'))}
    ${mapMarkup(list(data.layers))}${outputLibrary(files)}`;
  if (r.kind==='enmeval' || data.enmeval?.replay) return html`
    ${enmSummary(data,files)}
    ${modelCatalog(r.kind)}
    ${problems.map(problem=>message(typeof problem==='string'?problem:JSON.stringify(problem),'warn'))}
    ${mapMarkup(list(data.layers))}
    ${outputLibrary(files)}`;
  const counts=[];
  if (data.presences!=null) counts.push(['发生点',data.presences]);
  if (data.records!=null && (data.records>0 || r.kind==='prepare')) counts.push(['样本记录',data.records]);
  if (r.kind==='train') {
    if (data.reused_folds!=null) counts.push(['复用折拟合',data.reused_folds]);
    if (data.reused_full!=null) counts.push(['复用全量拟合',data.reused_full]);
  }
  const valid = data.validation_ready;
  const validationOnly=r.kind==='validate';
  const layers=validationOnly ? [] : list(data.layers);
  const tables=metricTables(data.metrics,validationOnly);
  return html`
    ${r.kind==='prepare' && html`<section class="panel stack">
      <h2>${valid===true ? '分折核查通过' : valid===false ? '分折需修正' : '核查报告已生成'}</h2>
      ${valid===true ? message('可以继续设置模型。此步骤尚未进行拟合。','good') :
        message('请先检查各折的类别与记录数，再重新核查。','warn')}
      ${problems.map(problem=>message(typeof problem==='string'?problem:JSON.stringify(problem),'bad'))}
      ${checkDetails(data,files)}
      <div class="row"><button class="utility" data-act="config" data-id="${r.id}" data-target="${valid ? 'models':'sampling'}">${valid?'沿用配置设置模型':'修改分折设置'}</button></div>
    </section>`}
    ${warningPanel(warnings,files,data.metrics)}
    ${solverReport(data.metrics)}
    ${glmSelection(data.metrics,validationOnly)}
    ${maxentSelections(data.metrics)}
    ${modelCatalog(r.kind)}
    ${validationOnly && validationSummary(data.validation)}
    ${!validationOnly && list(data.checks).length<=1 && counts.length>0 && html`<div class="numbers">${counts.map(([title,n])=>html`<div><small>${title}</small><strong>${fmt(n)}</strong></div>`)}</div>`}
    ${r.kind!=='prepare' && problems.map(problem=>message(typeof problem==='string'?problem:JSON.stringify(problem),'warn'))}
    ${designTable(data.cv_design,validationOnly)}
    ${r.kind==='train' && batchDetails(data)}
    ${tables.some(Boolean) && html`<section class="panel stack"><h2>模型评估</h2>
      <small>折外汇总按留出预测计算。${!validationOnly && '校准集分数仅描述拟合。'}缺失值显示为“—”。</small>${tables}</section>`}
    ${!validationOnly && html`<div class="row chart-links">${['importance.csv','curves.csv'].map((path,n)=>{
      const i=files.findIndex(f=>f.path===path);
      return i>=0 && html`<button class="utility" id="${n?'plot-curves':'plot-importance'}" data-act="plot" data-index="${i}">
        ${n?'查看响应曲线':'查看变量重要性'}</button>`;
    })}</div>`}
    ${mapMarkup(layers)}
    ${auditTables(files)}
    ${!validationOnly && supportTable(data.aoa)}
    ${!validationOnly && !layers.length && r.kind!=='prepare' && message('未生成可浏览的栅格图层。表格预测和统计请查看结果文件。')}
    ${!validationOnly && productGroups(data.products)}
    ${!validationOnly && thresholdTable(data.thresholds)}
    ${!validationOnly && rangeLinks(files)}
    ${outputLibrary(files)}`;
}
function outputLibrary(files) {
  return html`<section class="panel stack" id="output-library">
      <div class="row split file-filters"><h2>结果文件 · ${fmt(files.length)}</h2>
        <select id="file-group" aria-label="文件类型">${fileChoices(files)}</select>
        <input type="search" id="filter-files" aria-label="筛选结果文件" placeholder="按文件名或路径筛选"></div>
      ${files.some(v=>/(^|\/)scaled\//.test(v.path)) && html`<div class="row split">
        <small>scaled/ 中为交流用预测副本，正式结果保留原始精度。</small>
        <button type="button" id="scaled-files" data-act="scaled-files" class="link">只看导出副本</button></div>`}
      <div id="outputs"></div>
    </section>`;
}
const priority=['results.csv','results_partitions.csv','groups.csv','heldout.csv','partitions.csv','predictor_summary.csv','predictor_correlations.csv','samples.csv','fitted_models.csv','evaluations.csv','projection/ranges.csv','ODMAP.csv','report.html','report.md','audit.json'];
const catalogs=new WeakMap();
const pageSize=8;
function fileCatalog(files) {
  if (catalogs.has(files)) return catalogs.get(files);
  const counts=new Map();
  const rows=files.map((file,i)=>{
    const path=file.path.toLowerCase();
    const group=/\.csv$/.test(path)?'表格':/\.tiff?$/.test(path)?'栅格':
      /\.(html?|md|pdf|svg|png)$/.test(path)?'报告与图件':/\.json$/.test(path)?'模型与记录':'其他';
    counts.set(group,(counts.get(group)||0)+1);
    const rank=priority.indexOf(file.path);
    return {i,path,group,order:rank<0?100:rank};
  });
  rows.sort((a,b)=>a.order-b.order);
  const index={rows,counts};
  catalogs.set(files,index);
  return index;
}
function fileChoices(files) {
  const {counts}=fileCatalog(files);
  return html`<option value="">全部类型</option>${[...counts].map(([key,count])=>option(key,key+' · '+fmt(count),''))}`;
}
export function resultFiles(files, filter, group, page) {
  const {rows}=fileCatalog(files);
  const term=filter.trim().toLowerCase();
  const matches=!group && !term ? rows : rows.filter(item=>(!group || item.group===group) && item.path.includes(term));
  const total=matches.length;
  const last=Math.max(0,Math.ceil(total/pageSize)-1);
  const current=Math.min(last,Math.max(0,page));
  const start=current*pageSize;
  const visible=matches.slice(start,start+pageSize).map(({i})=>({...files[i],i}));
  return html`<div class="rows">${visible.map(f=>html`<div class="path">
    ${icon('file')}<div title="${f.path}"><b>${nameOf(f.path)}</b><small>${f.path} · ${bytes(f.size)}</small></div>
    ${/^(group_)?(importance|curves)\.csv$/i.test(nameOf(f.path)) && html`<button class="link" data-act="plot" data-index="${f.i}">绘图</button>`}
    ${/\.csv$/i.test(f.path) && html`<button class="link" data-act="table" data-index="${f.i}">预览</button>`}
    <button class="icon-button" aria-label="下载 ${f.path}" data-act="download" data-index="${f.i}">${icon('download')}</button>
    </div>`)}</div>
    ${!total && html`<small role="status">没有匹配的文件。请更改类型或搜索词。</small>`}
    ${total>0 && html`<div class="row split file-pages">
      <small role="status">显示 ${fmt(start+1)}–${fmt(start+visible.length)} 项，共 ${fmt(total)} 项</small>
      ${last>0 && html`<div class="row">
        <button class="link" id="files-prev" data-act="file-page" data-index="${current-1}" ${!current && 'disabled'}>上一页</button>
        <span>${current+1} / ${last+1}</span>
        <button class="link" id="files-next" data-act="file-page" data-index="${current+1}" ${current===last && 'disabled'}>下一页</button>
      </div>`}
    </div>`}`;
}

export function viewTable(id, path, size) {
  const d=dialog(nameOf(path),html`<small>${path}</small><div class="table-body">读取中…</div>
    <div class="row split"><button type="button" class="utility" data-prev>上一页</button>
    <small class="range" aria-live="polite"></small><button type="button" class="utility" data-next>下一页</button></div>`,'下载 CSV',true);
  const prev=$('[data-prev]',d), next=$('[data-next]',d);
  let offset=0, page=100, request;
  async function show(start) {
    request=new AbortController();
    prev.disabled=next.disabled=true;
    try {
      const value=await api(runPath(id,'/table?'+query({path,offset:start,limit:page})),{signal:request.signal});
      offset=start;
      paint($('.table-body',d),tabular(value.headers,value.rows));
      $('.range',d).textContent=value.rows.length?'第 '+(start+1)+' 至 '+(start+value.rows.length)+' 条':'没有更多记录';
      prev.disabled=start===0;
      next.disabled=!value.rows.length || !(value.truncated ?? value.rows.length===page);
    } catch(error) {
      if (!request.signal.aborted) $('.inline-error',d).textContent=error.message;
      prev.disabled=offset===0;
    }
  }
  prev.onclick=()=>show(Math.max(0,offset-page));
  next.onclick=()=>show(offset+page);
  $('form',d).onsubmit=async e=>{
    e.preventDefault();
    try { await download(runPath(id,'/file?'+query({path})),nameOf(path),size); }
    catch (error) { $('.inline-error',d).textContent=error.message; }
  };
  d.onclose=()=>request?.abort();
  show(0);
}

import {html,list,entries,fmt,message,tabular} from './ui.js';

const names={bm_FindOptimStat:'最优阈值与评分',bm_CalculateStatBin:'固定阈值评分',
  bm_CalculateStatAbun:'数值与分类评分',bm_BinaryTransformation:'预测值转换',bm_RangeSize:'范围变化',
  bm_SRE:'SRE 环境包络',bm_SampleBinaryVector:'二元分层抽样'};
const status={ok:'完成',undefined:'未定义',single_class:'类别不足',infinite:'无穷大',
  missing_data:'无有效配对',missing_input:'输入有缺失',no_common_cells:'无共同有效位置',zero_baseline:'基期为零'};
const show=n=>Number.isFinite(n)?Number(n.toPrecision(7)):'—';
const field=(name,n)=>n==null?'':html`<div><small>${name}</small><strong>${fmt(n)}</strong></div>`;
function scores(data) {
  return html`${tabular(['指标','报告得分','原始统计量','阈值','敏感度 (%)','特异度 (%)','状态'],
    data.results.map(v=>[v.metric_eval,...['best_stat','raw_stat','cutoff','sensitivity','specificity'].map(k=>show(v[k])),
      status[v.status] || v.status]))}
    ${data.operation==='bm_FindOptimStat'&&html`<small>搜索时报告得分按指标目标计算，原始统计量对应所选截断值。优化使用 ≥，非零截断处的敏感度和特异度按参考流程使用 &gt;。</small>`}
    <small>缺少定义或不适用的值显示为“—”。完整精度请查看结果表。</small>`;
}
function ranges(data) {
  const binary=data.basis==='binary';
  return html`<small>${binary?'按有无比较'+(data.threshold!=null?'，阈值 '+data.threshold+'。':'。'):
    '比较非负值升降，持平分为非零和零。升降不等同于适生区增减。'}仅统计共同有效位置。</small>
    ${tabular(['基期 → 对照期','共同有效',...(binary?['丧失','稳定有','稳定无','新增']:['降低','非零持平','零持平','升高']),
      '变化 (%)','状态'],data.comparisons.map(v=>[v.from+' → '+v.to,fmt(v.common_cells),
        ...['Loss','Stable_Pres','Stable_Abs','Gain'].map(k=>fmt(v.biomod2?.[k])),
        show(v.biomod2?.SpeciesRangeChange),status[v.percentage_status] || v.percentage_status]))}
    <small>计数单位为表格行或栅格像元。变化百分比采用 biomod2 口径，基期为零时无定义。</small>`;
}
function envelope(data,files) {
  return html`<small>每端分位比例 ${show(data.quant)}。包络上下限按各变量有效发生记录计算。</small>
    ${tabular(['变量','下界','上界','有效记录'],data.limits.map(v=>[v.variable,show(v.lower),show(v.upper),fmt(v.n)]))}
    <h3>情景预测</h3>
    ${tabular(['情景','类型','有效行 / 像元','查看'],entries(data.scenes).map(([scene,info])=>{
      const index=files.findIndex(file=>file.path===scene+'/predictions.csv');
      return [scene,info.kind==='raster'?'栅格':'表格',fmt(info.valid_pixels??info.n_used),
        index<0?'见图层与文件':html`<button class="link" data-act="table" data-index="${index}">预测表</button>`];
    }))}`;
}
export function biomodSummary(data,files) {
  if (!data?.operation) return message('缺少 biomod2 分析摘要，请检查归档文件。','warn');
  const i=files.findIndex(v=>v.path===data.file),values=files.findIndex(v=>v.path==='range_values.csv');
  return html`<section class="panel stack" id="biomod-summary">
    <div class="row split"><h2>${names[data.operation]||data.operation}</h2><small>${data.operation}</small></div>
    ${data.n_input!=null && html`<div class="numbers">
      ${field(data.layers?.length?'输入像元':'输入记录',data.n_input)}${field('有效',data.n_used)}
      ${field('未使用',data.omitted)}${field('发生记录',data.occurrences)}
      ${field('训练',data.calibration)}${field('验证',data.validation)}</div>`}
    ${list(data.warnings).map(text=>message(text,'warn'))}
    ${data.calibration!=null && html`<small>训练比例 ${show(data.ratio)} · 种子 ${data.seed} · 训练集发生点 ${fmt(data.calibration_presences)}。逐行归属见划分表。</small>`}
    ${list(data.results).length>0 && scores(data)}
    ${list(data.comparisons).length>0 && ranges(data)}
    ${list(data.limits).length>0 && envelope(data,files)}
    ${list(data.layers).length>0 && tabular(['目录','输入图层','阈值','有效像元','产物'],data.layers.map(v=>
      [v.folder,v.source,show(v.threshold),fmt(v.valid_pixels),list(v.outputs).includes('binary')?'二值图':'过滤图']))}
    ${i>=0 && html`<div class="row">
      <button id="bm-table" class="utility" data-act="table" data-index="${i}">预览结果表</button>
      ${values>=0 && html`<button class="utility" data-act="table" data-index="${values}">逐行变化</button>`}
      <button id="bm-primary" class="utility" data-act="download" data-index="${i}">下载 ${data.file}</button>
    </div>`}
  </section>`;
}

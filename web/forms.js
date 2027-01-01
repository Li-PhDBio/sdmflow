import {maxentTools} from './maxent_tuning.js';
import {glmnet,nnet,fixedDnn,inactiveAxis,solverNotes} from './solvers.js';
import {areaEntry,rangeEntry} from './spatial.js';
import {predictorTools,selectionTools,aoaTools,climateTools,normalizeAdvanced} from './advanced.js';
import {html, icon, nameOf, shortId, option, message, entries, list, tabular, pieces, ask} from './ui.js';

export const responses = {
  presence:'出现点与背景', binary:'实测有无', count:'计数', relative:'相对丰度',
  abundance:'丰度', multiclass:'多分类', ordinal:'有序分类'
};
export const cvNames = {
  kfold:'随机 K 折', random:'随机留出', block:'空间四分块', group:'按采样地点分组', grid:'空间网格分块', strat_x:'按经度分层',
  strat_y:'按纬度分层', strat_both:'经纬双向分层', env_all:'逐变量环境分层',
  'env:1':'第一变量分层', user:'CSV 折表', calibration:'训练掩码矩阵',
  biomod_kfold:'参考 K 折', biomod_random:'参考随机留出', biomod_sample:'二元向量抽样'
};
export const fileSlots = {
  background_file:['独立背景表','csv'],
  bias_layer:['调查强度栅格','raster'],observations:['观测记录表','csv'], evaluation:['独立评估表','csv'], layers:['当前环境图层','raster',true],
  mask:['研究区掩膜','raster'], template:['输出网格模板','raster'], priority_masks:['优先掩膜','raster',true]
};
const binary = p => ['binary','presence'].includes(p.response);
const category = p => ['multiclass','ordinal'].includes(p.response);
const titles = values => Object.fromEntries(values.map(key => [key,key]));
const metrics = (p,b) => binary(p) ? list(b.metrics).filter(v => v !== 'MPA') :
  category(p) ? ['Accuracy','F1','Recall','Precision'] : ['RMSE','MAE','MSE','Max_error','Rsquared','Rsquared_aj'];
function ensembles(p) {
  if (category(p)) return {EMmode:'类别众数 · EMmode', EMfreq:'众数频率 · EMfreq'};
  const values = {EMmean:'算术均值 · EMmean',EMmedian:'中位数 · EMmedian',EMwmean:'按指标加权 · EMwmean'};
  if (binary(p)) values.EMca = '投票比例 · EMca';
  return values;
}
// Historical projects can omit either field independently. Only fresh drafts inherit bootstrap values.
export const legacyMaxnet=Object.freeze({maxnet_iterations:600,maxnet_restart:false});
const featureChoices={auto:'自动 · auto',...titles(['L','LQ','LQH','LQPH','H','Q','P','LP','LH','QP','QH','PH','LQP','LPH','QPH'])};
function checkFeatures(values,count) {
  for (const value of values) {
    if (typeof value!=='string' || !Object.hasOwn(featureChoices,value)) {
      throw new Error('MAXNET 特征类请使用 auto 或按 L、Q、P、H 顺序填写不重复的非空组合。');
    }
    if (count!=null && count<2 && value.includes('P')) throw new Error('MAXNET 乘积特征 P 至少需要两个环境预测变量。');
  }
}
export function checkMaxnet(p) {
  if (!p.models.includes('MAXNET')) return;
  const n=p.layers.length+p.table_columns.length;
  checkFeatures([p.parameters.maxnet_features ?? 'auto'],n);
  if (p.tune) checkFeatures(list(p.search.MAXNET?.axes?.maxnet_features),n);
}
const fieldValue = (p,key) => key.split('.').reduce((obj,k) => obj?.[k], p)
  ?? (key==='parameters.maxnet_iterations' ? legacyMaxnet.maxnet_iterations : key==='parameters.maxnet_features'?'auto':undefined);
const validMaxnetLimit = n => Number.isInteger(n) && n>=50 && n<=20000;
const grid = (...children) => html`<div class="fields">${children}</div>`;
const extra = (title,...children) => html`<details class="extra"><summary>${title}</summary><div class="stack">${children}</div></details>`;
const section = (name,...children) => html`<section class="panel stack"><h2>${name}</h2>${children}</section>`;
const hint = text => html`<small>${text}</small>`;
const select = (p,key,name,values) => html`<label>${name}<select data-field="${key}">
  ${entries(values).map(([v,title]) => option(v,title,fieldValue(p,key)))}</select></label>`;
function num(p,key,name,min=0,max=null,step=1,optional=false,disabled=false) {
  return html`<label>${name}<input type="number" data-field="${key}" min="${min}" max="${max}" step="${step}"
    value="${fieldValue(p,key)}" ${disabled && 'disabled'} ${!optional && "required"}></label>`;
}
const text = (p,key,name,format = 'text',placeholder='') => {
  const value = fieldValue(p,key);
  return html`<label>${name}<input type="text" data-field="${key}" data-format="${format}" value="${Array.isArray(value) ? value.join(', ') : value}" placeholder="${placeholder}"></label>`;
};
const check = (p,key,name,disabled=false) => html`<label class="check"><input type="checkbox" data-field="${key}" ${disabled && 'disabled'}
  ${fieldValue(p,key) && 'checked'}>${name}</label>`;
function choices(p,key,names) {
  return html`<div class="pick-grid">${names.map(v => html`<label class="choice">
    <input type="checkbox" data-array="${key}" value="${v}" ${list(p[key]).includes(v) && 'checked'}>${v}</label>`)}</div>`;
}
export function fileField(p,key,description='') {
  const [title,,many] = fileSlots[key];
  const paths = many ? list(p[key]) : [p[key]].filter(Boolean);
  return html`<div class="filefield">
    <div class="row split">
      <div><h3>${title}${paths.length > 1 ? ' · '+paths.length : ''}</h3>${description && hint(description)}</div>
      <button id="pick-${key}" class="utility" data-act="pick" data-key="${key}">${icon('projects')}${paths.length ? '更换' : '选择文件'}</button>
    </div>
    ${paths.length > 0 && html`<div class="paths">${paths.map((file,i) => html`<div class="path">
      ${icon('file')}<div><b>${nameOf(file)}</b><small>${file}</small></div>
      <button class="icon-button" aria-label="移除 ${nameOf(file)}" data-act="remove-file" data-key="${key}" data-index="${i}">${icon('close')}</button>
    </div>`)}</div>`}
  </div>`;
}
export function dataForm(s) {
  const p = s.project;
  return html`${section('发生记录',
    fileField(p,'observations','单个物种的 UTF-8 CSV 文件'),
    grid(select(p,'response','响应类型',responses),html`<label>环境预测变量来源
      <select id="source-mode"><option value="raster" ${!s.table && 'selected'}>GeoTIFF 图层</option>
      <option value="table" ${s.table && 'selected'}>记录表中的数值列</option></select></label>`),
    hint(p.response==='presence' ? '背景点描述可用环境，不能作为实测缺失点。' :
      p.response==='binary' ? '实测有无使用 0 和 1 编码，不自动抽取背景点。' :
      category(p) ? '类别从 0 连续编号。每个训练折须覆盖预测类别。' : '请在 response 列提供对应类型的数值。'),
    p.observations && html`<div><button class="link" id="preview" data-act="preview">${s.preview?'收起预览':'预览记录'} ${icon('next')}</button></div>`,
    s.preview && html`<div class="stack">${tabular(s.preview.headers,s.preview.rows)}
      ${hint('仅预览部分原始记录。有效样本数以完整核查结果为准。')}</div>`)}
    ${section('环境数据',s.table ?
      html`${text(p,'table_columns','预测变量列名','list','例如 bio01, bio07, bio12')}
        ${hint('用逗号分隔。请排除响应、验证折号、训练掩码和权重列。')}` :
      html`${fileField(p,'layers','选择 1 至 24 张单波段栅格，文件名对应变量名')}
        ${p.layers.length>0 && p.layers.every(path=>/\.tiff?$/i.test(path)) && html`<div>
          <button id="raster-check" class="link" data-act="raster">核查图层元数据 ${icon('next')}</button></div>`}
        ${select(p,'alignment','栅格对齐方式',{strict:'严格对齐',nearest:'最邻近重采样',bilinear:'双线性重采样'})}`,
      check(p,'na_rm','排除训练表与外部评估中环境变量缺失的记录'),
      hint('启用后将排除原因写入 excluded_environment.csv。关闭时按原有输入规则核查。'),
      extra('分类变量、独立评估与空间范围',text(p,'categorical','分类变量名','list','可选，以逗号分隔'),
        fileField(p,'evaluation'),!s.table && fileField(p,'mask'),!s.table && fileField(p,'template')))}
    ${areaEntry(s)}
  `;
}
export function samplingForm(s) {
  const p = s.project;
  const weights = {...(binary(p) ? {balanced:'类别平衡'} : {}),uniform:'等权',user:'CSV 权重列'};
  const methods = {...cvNames};
  if (!binary(p)) delete methods.biomod_sample;
  const custom = p.pseudo_absence === 'user';
  const random = ['random','biomod_random','biomod_sample'].includes(p.cv);
  const folds = !random && !['user','calibration','block'].includes(p.cv);
  return html`${section('交叉验证',grid(
      select(p,'cv','分折策略',methods), folds && num(p,'folds','折数',2,30),
      p.cv==='group' && text(p,'cv_group','地点列名','text','例如 site_id'),
      p.cv==='calibration' && text(p,'calibration_column','指定单个训练掩码列','optional','留空时读取所有符合规则的列'),
      p.cv==='grid' && num(p,'cv_block_km','分块边长（km）',0.000001,20040,'any'),
      ['random','calibration','biomod_random','biomod_sample','group','grid','user','kfold'].includes(p.cv) && num(p,'cv_buffer_km','验证缓冲距离（km）',0,20040,'any'),
      random && num(p,'training_fraction','训练比例',0.0001,0.9999,'any'),
      num(p,'cv_repetitions','验证重复次数',1,50),num(p,'seed','随机种子',1,Number.MAX_SAFE_INTEGER),
      select(p,'weights','样本权重',weights),
      p.weights === 'balanced' && num(p,'prevalence','目标出现比例',0.0001,0.9999,'any',true)),
      rangeEntry(s),
      p.cv==='group' && hint('同一地点的记录保留在同一折。独立评估表需提供同名列且不得与训练地点重叠。自动栅格背景请改用空间网格分块。'),
      p.cv==='grid' && hint('同一网格内的记录进入同一折。请按研究设计核对分块边长。'),
      p.cv_buffer_km>0 && hint(['group','grid','user','kfold'].includes(p.cv)?
        '按验证折分别排除缓冲半径以内（含边界）的训练记录。保留每条记录的验证身份，全量拟合使用全部有效行。暂不与 AOA 同用。':
        '留出点缓冲区内的训练记录会被排除，也不进入本次全量拟合。'),
      p.cv==='block' && hint('按地理位置划分四个区域。请核对每个折中的类别与空间覆盖。'),
      p.cv==='calibration' && hint('掩码中的 TRUE 用于训练，FALSE 用于留出，NA 不进入该折训练或验证。'),
      ['user','calibration'].includes(p.cv) && hint('自定义分折须在观测表提供相应列。出现点与背景模式另需使用 CSV 背景掩码。'),
      extra('样本处理与分层',grid(num(p,'thin_km','空间稀疏化距离（km）',0,20040,'any'),
        select(p,'balance','分层依据',{presences:'出现或高响应样本',absence:'缺失或低响应样本',all:'所有样本'})),
        check(p,'deduplicate','合并同像元的同类重复记录')))}
    ${p.response==='presence' && section('背景与伪缺失点', grid(
      select(p,'pseudo_absence','抽样方式',{random:'随机抽样',disk:'距离范围',sre:'包络之外',user:'使用 CSV 掩码'}),
      !custom && num(p,'background','每组背景点数',1,100000),
      num(p,'pa_repetitions','抽样重复次数',1,50),num(p,'pa_seed','独立抽样种子',1,2147483647,1,true),
      p.pseudo_absence==='disk' && num(p,'min_km','最小距离（km）',0,20040,'any'),
      p.pseudo_absence==='disk' && num(p,'max_km','最大距离（km）',0,20040,'any',true),
      p.pseudo_absence==='sre' && num(p,'sre_quantile','包络分位数',0,0.49999,'any')),
      ((!s.table && p.pseudo_absence==='random') || p.bias_layer) &&
        extra('调查强度加权'+(p.bias_layer?' · 已选择':''),
          fileField(p,'bias_layer','可选的单波段 GeoTIFF，不用作预测变量。'),
          hint('按相对正权重无放回抽样。0 与 NoData 不参与，负值会报错。仅用于随机栅格背景，不与参考采样、聚合、分类优先或 AICc 背景域并用。')),
      !custom && extra('分组数量与参考采样',
        text(p,'background_sizes','各组背景点数','numbers','留空使用统一数量，或按组以逗号分隔'),
        check(p,'reference_sampling','使用参考采样序列'),
        !s.table && num(p,'aggregation','参考抽样网格聚合倍数',1,1024),
        !s.table && fileField(p,'priority_masks','仅用于含分类变量的参考栅格抽样')))}
    ${predictorTools(p)}
    ${section('运行前核查',hint('导出分折、样本和排除原因。此步骤不拟合模型。'),
      html`<div><button class="primary" id="prepare" data-act="prepare">仅核查并导出分折</button></div>`)}
  `;
}

export function validationConflicts(p) {
  const issues=[];
  if (p.pa_repetitions!==1 || p.cv_repetitions!==1) issues.push('请在采样与分折中将背景和验证重复次数均设为 1。');
  if (entries(p.models_pa).length) issues.push('请在完整工程配置中清除按算法分配的背景组。');
  if (p.cv==='strat_both' || (p.cv==='env_all' && p.layers.length+p.table_columns.length>1)) {
    issues.push('当前策略会自动产生多次划分，请选择单个方向或单个变量的分层策略。');
  }
  if (list(p.range_pairs).length || list(p.binary_metrics).length || list(p.filter_metrics).length) {
    issues.push('请移除附加二值、过滤指标和变化配对。仅验证不会执行投影。');
  }
  if (entries(p.scenarios).length || entries(p.prediction_stacks).length || list(p.projection_members).length) {
    issues.push('请先移除投影情景、已有预测栈和归档成员。');
  }
  if (p.aoa) issues.push('请关闭模型适用范围诊断。');
  if (p.member_source!=='full' || p.selection_dataset!=='auto' || p.selection_metric ||
      p.score_threshold!=null || p.min_auc!=null || p.weight_decay!=null || list(p.ensemble_rules).length ||
      list(p.chosen_members).length || entries(p.user_scores).length || p.group_diagnostics) {
    issues.push('请移除集合筛选、权重衰减和组诊断，成员来源恢复为全量，筛选依据恢复为自动。');
  }
  return issues;
}
const hasIterationAxis=p=>Object.hasOwn(p.search.MAXNET?.axes || {},'maxnet_iterations');
export function reviewMaxnet(p) {
  if (glmnet(p)) throw new Error('glmnet 参考路径不使用原生迭代与重启预设。');
  if (hasIterationAxis(p)) throw new Error('调参时迭代上限由 MAXNET 候选网格指定，请在网格中核对。');
  const limit=Math.max(5000,p.parameters.maxnet_iterations ?? legacyMaxnet.maxnet_iterations);
  if (p.parameters.maxnet_iterations===limit && p.parameters.maxnet_restart) return false;
  p.parameters.maxnet_iterations=limit;
  p.parameters.maxnet_restart=true;
  return true;
}
const glmMetrics=p=>binary(p)?{TSS:'TSS',ROC:'ROC'}:
  ['count','abundance'].includes(p.response)?{RMSE:'RMSE',Rsquared:'R²'}:{};
export function glmIssue(p) {
  const g=p.parameters.glm_tuning;
  if (!g) return '';
  if (!p.models.includes('GLM')) return '请选中 GLM 或关闭 GLM 公式调优。';
  if (p.tune) return 'GLM 公式调优与通用联合调参不可同时启用。';
  if (!g.do_formula && !g.do_step_aic) return 'GLM 公式选择与逐步选择至少启用一项。';
  if (!g.do_formula && p.formula==='s_smoother') return '逐步选择不支持平滑项，请调整 GLM 公式。';
  const metrics=glmMetrics(p);
  if (!Object.keys(metrics).length || g.do_formula && !Object.hasOwn(metrics,g.metric_eval) &&
      ![undefined,'auto',...(binary(p)?['AUCroc']:[])].includes(g.metric_eval)) return '当前响应类型与所选 GLM 评价指标不兼容。';
  return '';
}
function glmTools(p) {
  const g=p.parameters.glm_tuning,choices=glmMetrics(p);
  if (!g && (!p.models.includes('GLM') || !Object.keys(choices).length)) return '';
  if (g?.metric_eval==='auto') choices.auto='自动';
  if (binary(p) && g?.metric_eval==='AUCroc') choices.AUCroc='ROC';
  const issue=glmIssue(p);
  return html`${issue && message(issue,'warn')}
    ${extra('GLM 公式调优'+(g?' · 已启用':''),
      html`<label class="check"><input type="checkbox" id="glm-tuning" ${g&&'checked'} ${p.tune&&!g&&'disabled'}>
        在各训练折内选择 GLM 公式</label>`,
      hint('仅 GLM 使用无岭的参考拟合。保留工程的岭系数，不与通用联合调参同时使用。'),
      g && !p.tune && (p.search.GLM||p.grid.GLM) && hint('已暂停通用 GLM 网格。本次拟合不提交这些候选，工程草稿仍保留。'),
      g && check(p,'parameters.glm_tuning.do_formula','在候选公式中选择'),
      g && check(p,'parameters.glm_tuning.do_step_aic','使用信息准则逐步选择'),
      g && grid(g.do_step_aic && select(p,'parameters.glm_tuning.metric_aic','信息准则',
        {AIC:'AIC',BIC:'BIC · 参考口径 log(变量数)',BIC_n:'BIC · 标准口径 log(样本数)'}),
        g.do_formula && select(p,'parameters.glm_tuning.metric_eval','评价指标',choices)))}`;
}
export function modelsForm(s) {
  const p = s.project;
  const names = list(s.boot.models?.[p.response]);
  const filters = metrics(p,s.boot);
  const manualDnn=p.models.includes('DNN') && !fixedDnn(p) && !(p.reference_options && p.dnn_recipe==='inherit');
  const ann=p.models.includes('ANN');
  const rateUnused=!manualDnn && (!ann || nnet(p));
  const fixed=!manualDnn && !ann;
  const onlyFixedDnn=p.models.length===1 && p.models[0]==='DNN' && fixedDnn(p);
  const dnnChoices={inherit:'手动参数',cito_default:'cito 默认',cito_lower:'cito 低学习率',selu_adam:'SELU · Adam',selu_sgd:'SELU · SGD',tanh_sgd:'tanh · SGD'};
  if (binary(p) || p.dnn_recipe==='cito_matched') dnnChoices.cito_matched='cito 对照 · 固定 16/8';
  return html`${section('单模型',hint('可选算法由服务器根据响应类型提供。校准集、验证折和独立评估各自报告。'),
    choices(p,'models',names),
    list(p.models).filter(v => !names.includes(v)).map(v =>
      message(v+' 在此服务器上不可用。请在完整配置中移除或更换。','warn')),
    grid(num(p,'workers','并行训练上限',1,8),num(p,'importance_reps','变量重要性置换次数',0,100)),
    html`<label class="check"><input id="validate-only" type="checkbox" ${s.validateOnly && 'checked'}>仅做交叉验证，不重拟合全量模型</label>`,
    s.validateOnly && hint('本次只输出分折评价、折模型和折外预测。可以联合调参。工程版本仍保存原始参数，运行方式在本次任务中记录。'),
    check(p,'reference_options','按算法应用参考参数'),
    check(p,'tune','仅在外层训练数据内调参',(onlyFixedDnn||p.parameters.glm_tuning||p.parameters.maxent_tuning)&&!p.tune),
    glmTools(p),
    maxentTools(s),
    onlyFixedDnn && hint('当前 DNN 配方固定参数，不使用联合调参。切换配方或增加可调算法可恢复候选设置。'),
    check(p,'aoa','计算模型适用范围（AOA）'),
    aoaTools(p),
    p.tune && !onlyFixedDnn && searchPanel(p,filters),
    selectionTools(p),
    solverNotes(p),
    p.bigboss_options && message('此工程沿用旧版 Bigboss 参数，切换参考参数前须从完整配置中关闭。','warn'),
    !s.validateOnly && extra('单模型诊断范围',
      hint('各项留空表示全部。按算法名称或环境变量名填写，多个名称用逗号分隔。'),
      text(p,'diagnostic_models','诊断算法','list',p.models.join(', ')),
      grid(text(p,'importance_variables','置换重要性变量','list','全部变量'),
        text(p,'curve_variables','响应曲线变量','list','全部变量')),
      hint('置换次数为 0 时不计算变量重要性。双变量响应曲线至少选择两个变量。集合组诊断在下方单独设置。')),
    extra('算法参数与响应曲线',
      grid(select(p,'formula','GLM 公式',{simple:'一次项',quadratic:'二次项',polynomial:'三次多项式',s_smoother:'平滑项'}),
        num(p,'ridge','岭系数',0,null,'any'),num(p,'interactions','交互项阶数',0,2),
        num(p,'sre_quantile','SRE 分位数',0,0.49999,'any'),
        num(p,'tree.trees','树数量',1,2500),num(p,'tree.depth','树深度',1,20),
        num(p,'tree.cta_xval','CTA 内置验证折数',0,50),
        num(p,'tree.gbm_cv_folds','GBM 内置验证折数',0,10),
        num(p,'tree.gbm_depth','GBM 深度',1,20),num(p,'tree.gbm_shrinkage','GBM 学习率',0.000001,1,'any'),
        num(p,'parameters.smoothing','GAM 平滑惩罚',0,null,'any'),
        select(p,'parameters.maxnet_solver','MAXNET 求解器',{native:'原生求解器',glmnet:'glmnet · maxnet 0.1.4 对照'}),
        select(p,'parameters.maxnet_features','MAXNET 特征类',featureChoices),
        num(p,'parameters.maxnet_penalty','MAXNET 正则乘数',0.001,10000,'any'),
        num(p,'parameters.maxnet_iterations','MAXNET 迭代上限',50,20000,1,false,glmnet(p)),
        check(p,'parameters.maxnet_restart','MAXNET 自适应重启',glmnet(p)),
        html`<div class="end"><button type="button" class="utility" id="maxnet-review" data-act="maxnet-review"
          aria-describedby="maxnet-review-note" ${(hasIterationAxis(p)||glmnet(p))&&'disabled'}>收敛复查</button></div>`,
        select(p,'parameters.ann_optimizer','ANN 优化器',{adam:'Adam',nnet:'nnet · 全批 BFGS'}),
        num(p,'parameters.ann_units','ANN 隐藏单元',1,256),
        select(p,'dnn_recipe','DNN 训练方式',dnnChoices),
        num(p,'parameters.learning_rate',nnet(p)?'DNN 学习率':'神经网络学习率',0.000001,1,'any',false,rateUnused),
        num(p,'parameters.batch',nnet(p)?'DNN 批大小':'神经网络批大小',1,4096,1,false,rateUnused),
        num(p,'parameters.decay','权重衰减',0,10,'any',false,fixed),
        num(p,'parameters.epochs','训练轮数 / 迭代上限',1,10000,1,true,fixed),
        select(p,'curve_fixed','曲线固定值',{mean:'均值',median:'中位数',min:'最小值',max:'最大值'})),
      ['group','grid'].includes(p.cv) && hint('按地点或网格验证时，CTA、GBM 按行执行的内置交叉验证需设为 0，并关闭会覆盖该值的预设。'),
      hint('原生 MAXNET 特征筛选可选自动或有序组合。L 为线性，Q 为二次，P 为乘积，H 为铰链。P 至少需要两个预测变量。'),
      html`<small id="maxnet-review-note">${glmnet(p)?'glmnet 采用纯 Rust 实现的 maxnet 0.1.4 参考路径。仅限等权、连续预测变量，不设置目标出现比例。固定 200 级路径、100,000 次坐标扫描上限，相对二项偏差步长判据 1 × 10⁻⁷。原生上限与重启值保留但不参与计算。':hasIterationAxis(p)
        ? '已配置 MAXNET 迭代上限搜索轴，调参时网格中的 maxnet_iterations 优先。复查预设已停用，请在候选网格中核对上限。'
        : '收敛复查只调整当前草稿的 MAXNET 设置。开启自适应重启，并将上限提高至至少 5,000 次，保留更高值。请确认已选择 MAXNET 后手动训练。'}</small>`,
      nnet(p) && hint('ANN 的 nnet 优化器使用全批 BFGS。对照设置为 6 个隐藏单元、衰减 0.05、最多 300 步。学习率和小批次不参与 ANN 拟合。'),
      p.dnn_recipe==='cito_matched' && hint('cito 对照只用于二元响应。固定 16/8 层宽、tanh、Adam、80 轮、批量 32，以样本标准差标准化。DNN 不参与调参。'),
      !glmnet(p) && hint('新建工程的 MAXNET 上限为 5,000 次，默认启用自适应重启。历史工程缺失的参数分别按 600 次和关闭重启读取。允许范围为 50 至 20,000 次。停止判据为 1 × 10⁻⁶。重启会重置加速动量，不能保证收敛。Java MAXENT 独立设置。'),
      check(p,'bivariate','生成双变量响应曲线'),
      hint('参考参数或调参结果可能覆盖手动值。请在输出中核对每个拟合的实际参数。')))}
    ${(!s.validateOnly || validationConflicts(p).length>0) && section('集合模型',
      grid(select(p,'ensemble','基础集合方法',ensembles(p)),
        binary(p) && num(p,'cutoff','主图二值截断值',0,1,'any')),
      binary(p) && check(p,'auto_threshold','单模型在各训练折上选择 TSS 截断值'),
      binary(p) && check(p,'scale_models','在训练折内校准预测值'),
      extra('成员来源与独立筛选规则',
        grid(select(p,'member_source','成员来源',{full:'全量模型',folds:'折模型',both:'全量与折模型'}),
          select(p,'em_by','分组方式',{'PA+run':'逐次集合',PA:'按背景组','PA+algo':'按背景与算法',algo:'按算法',all:'合并所有重复'}),
          select(p,'selection_dataset','筛选依据',{auto:'自动（折模型用验证，全量用校准）',biomod:'biomod2 全组统一',calibration:'校准集',validation:'验证折',evaluation:'独立评估集'}),
          num(p,'weight_decay','EMwmean 权重衰减 d',Number.MIN_VALUE,null,'any',true)),
        html`<small>可填写任意正数，留空使用默认权重。</small>
          <p class="notice warn" role="status" id="weight-direction" ${!(p.weight_decay>0 && p.weight_decay<1)&&'hidden'}>
            当前 0 &lt; d &lt; 1，排名较低的成员会获得更高权重。请确认方向符合预期。
          </p>`,
        p.selection_dataset==='biomod' && message('原模型目录中有验证得分时，全组统一按验证集筛选。缺分成员不回退到校准得分。'+
          (p.member_source==='full'?'只选全量模型可能没有可用成员，建议选择折模型或全量与折模型。':'')+'使用自定义评分时按所填数值筛选。',
          p.member_source==='full'?'warn':'info'),
        text(p,'chosen_members','限定成员编号','list','可选，多个编号以逗号分隔'),
        !list(p.ensemble_rules).length && grid(select(p,'selection_metric','单项筛选指标',{'':'不筛选',...titles(filters)}),
          num(p,'score_threshold','筛选分数阈值',-1e12,null,'any',true)),
        list(p.ensemble_rules).map((rule,i) => html`<div class="row split">
          <span>${rule.method} · ${rule.metric} · ${rule.threshold ?? '自动'} · ${rule.mode==='reference' ? '参考规则' : '绝对阈值'}</span>
          <button class="link danger" data-act="remove-rule" data-index="${i}">移除</button></div>`),
        html`<div><button class="utility" data-act="add-rule">${icon('plus')} 添加独立规则</button></div>`,
        hint('独立规则分别筛选成员，添加后暂停单项筛选。全数据模型没有自己的留出折。')),
      extra('集合组诊断'+(p.group_diagnostics?' · 已启用':''),
        html`<label class="check"><input id="group-diagnostics" type="checkbox" ${p.group_diagnostics && 'checked'}>启用集合组诊断</label>`,
        hint('响应曲线和组内重要性使用实际贡献成员的共同训练样本。变量和组名留空时全选。'),
        p.group_diagnostics && check(p,'group_diagnostics.pooled_oof','按样本合并留出成员预测并评估'),
        p.group_diagnostics?.pooled_oof && hint('每条记录仅使用未训练该行的折模型。请在成员来源中选择折模型或全量与折模型。成员筛选可能已用过验证分数。'),
        p.group_diagnostics && grid(
          text(p,'group_diagnostics.variables','环境预测变量','list','多个名称以逗号分隔'),
          text(p,'group_diagnostics.groups','集合组编号','list','多个编号以逗号分隔'),
          num(p,'group_diagnostics.importance_reps','组内置换次数',0,20),
          num(p,'group_diagnostics.curve_points','曲线取值点数',0,501),
          select(p,'group_diagnostics.curve_fixed','其他变量固定值',{mean:'均值',median:'中位数',min:'最小值',max:'最大值'})),
        p.group_diagnostics && hint('置换可选 0 至 20 次，曲线可选 0 或 2 至 501 点。设为 0 可关闭对应输出。仅需合并留出评估时，可将两者设为 0。')))}

    ${!s.validateOnly && extra('多物种批量训练',
      hint('为每个物种选择一份独立 CSV。提交前可核对清单，同一批最多 16 项。'),
      html`<div><button id="batch-species" class="utility" data-act="batch-species">${icon('projects')} 选择多个物种记录表</button></div>`)}
    ${extra('ODMAP 研究信息',grid(text(p,'odmap.1','研究标题'),text(p,'odmap.2','作者'),
      text(p,'odmap.5','建模目标'),text(p,'odmap.8','研究地点'),text(p,'odmap.11','研究时段'),
      text(p,'odmap.29','物种记录来源'),text(p,'odmap.42','环境预测变量来源'),text(p,'odmap.46','环境预测变量覆盖时段')))}
    ${s.validateOnly && html`<div id="validation-issues" aria-live="polite"></div>`}
    <div class="row split"><button class="link" data-act="raw">完整工程配置</button>
      ${s.validateOnly ? html`<button class="primary" data-act="validate" id="validate">开始交叉验证</button>` :
        html`<button class="primary" data-act="train" id="train">开始建模</button>`}</div>`;
}
export function scenes(p,group,title,explain) {
  const items = entries(p[group]);
  return section(title, hint(explain),
    items.map(([name,paths]) => html`<div class="scene">
      <div class="row split"><h3>${name}</h3>
      <button class="link danger" data-act="remove-scene" data-group="${group}" data-name="${name}">移除</button></div>
      <small>${paths.map(nameOf).join('、')}</small>
      <details><summary>文件路径 · ${paths.length}</summary>${paths.map(path => html`<small>${path}</small>`)}</details>
    </div>`),
    html`<div><button class="utility" data-act="scene" data-group="${group}">${icon('plus')} ${group==='scenarios' ? '添加情景' : '添加预测栈'}</button></div>`);
}
function exportScale(p) {
  const thousand=binary(p)||p.response==='relative';
  if (!thousand && !['count','abundance'].includes(p.response)) return '';
  return section('预测值导出副本',
    thousand?check(p,'projection_on_0_1000','另存一份 0–1000 尺度的预测值'):
      num(p,'projection_digits','副本保留小数位数（留空不生成）',0,9,1,true),
    !thousand && hint('可填 0 至 9 的整数，0 表示取整。'),
    hint('仅将单模型与集合的主预测值额外写入 scaled/，用于交流。原始预测、阈值、集合计算和正式图层保持不变。'));
}

export function projectionForm(s) {
  const p = s.sourceResponse ? {...s.project,response:s.sourceResponse} : s.project;
  const stack = entries(p.prediction_stacks).length > 0;
  const rasters = paths => list(paths).length && paths.every(v => /\.tiff?$/i.test(v));
  const periods = [...(!stack && rasters(p.layers) ? ['current'] : []),
    ...entries(stack ? p.prediction_stacks : p.scenarios).filter(([,v]) => rasters(v)).map(([key])=>key)];
  const candidates=s.runs.filter(r=>['train','assemble','enmeval'].includes(r.kind)&&r.status==='completed');
  const source=html`<label>选择运行<select id="run-source">${option('','使用当前工程，随训练投影',s.source)}
    ${candidates.map(r=>option(r.id,(r.kind==='enmeval'?'ENMeval · ':'')+r.name+' · '+shortId(r.id),s.source))}</select></label>`;
  if (s.source && s.sourceEnm) {
    const vars=list(s.sourceEnm.variables);
    return html`<div id="enm-replay" class="stack">
      ${section('用已保存模型投影',source,
        message('沿用原模型的预测尺度和限幅。只读取新环境，不重新拟合或评估。'),
        vars.length>0 && hint('所需变量 · '+vars.join('、')),
        !s.members ? hint('正在读取模型清单…') : s.members.length ? html`
          <h3>已保存的全量模型 · ${s.members.length}</h3>
          <small>ENM002 表示候选 #2。留空使用全部已保存模型。</small>
          ${choices(p,'projection_members',s.members)}
          ${p.projection_members.some(m=>!s.members.includes(m)) && html`<div>
            ${message('所选模型编号不在该归档中。','warn')}<button class="link" data-act="clean-members">移除无效编号</button></div>`}`:
          message('此运行没有可供投影的全量模型，请切换来源。','warn'))}
      ${section('新环境',fileField(p,'layers','选择一张包含所需列的 CSV 或一组同名 GeoTIFF。只投影附加情景时可留空。'),
        extra('栅格对齐、模板与掩膜'+(p.mask||p.template?' · 已选择文件':''),
          select(p,'alignment','栅格对齐方式',{strict:'严格对齐',nearest:'最邻近重采样',bilinear:'双线性重采样'}),
          fileField(p,'template'),fileField(p,'mask')))}
      ${scenes(p,'scenarios','附加情景','可同时投影到不同环境，每个情景选择一张 CSV 或一组栅格。')}
      ${!p.layers.length && !entries(p.scenarios).length && message('请先添加一个新环境或情景。')}
      <div class="row end"><button id="project" class="primary" data-act="project">用已保存模型投影</button></div>
    </div>`;
  }
  return html`
    ${section('模型来源',source,
      s.source && (!s.members ? hint('正在读取归档成员…') :
        extra('归档成员 · '+s.members.length,hint('留空使用默认成员。单独选择折模型后可以直接投影。'),
          choices(p,'projection_members',s.members))),
      s.source && fileField(p,'layers','仅使用其他情景时可移除当前环境。'),
      s.source && hint('当前环境可选多张 GeoTIFF 或单个 CSV。归档成员和预测栈仅用于批量投影。保存工程会保留设置，重开后请再次选择来源运行。'),
      s.source && p.aoa && message('归档投影与重组不生成新的 AOA。当前草稿保留训练时的设置。','warn'),
      s.source && s.members && p.projection_members.some(m=>!s.members.includes(m)) &&
        html`<div>${message('部分已选编号不在当前归档中。','warn')}
          <button class="link" data-act="clean-members">移除无效编号</button></div>`)}
    ${scenes(p,'scenarios','环境情景','为每期选择与训练变量同名的栅格，或含全部变量的单个 CSV。')}
    ${s.source && scenes(p,'prediction_stacks','已有单模型预测栈','同一时段使用成员预测图或一张预测表。只要有预测栈，批量投影就忽略环境输入，不生成环境外推计数。')}
    ${s.source && stack && section('成员预测缺失',
      check(p,'ensemble_na_rm','仅使用当前位置有有效预测的成员'),
      hint('按位置记录可用成员数量。正式结果与严格 R 参考口径分别保存，便于核对权重差异。'))}
    ${(!s.validateOnly || s.source) && (!s.source || s.sourceResponse) && exportScale(p)}
    ${climateTools(s)}
    ${binary(p) && section('二值与过滤输出',
      hint('两栏独立选择。每期复用相应训练截断值，低于截断值时过滤图记为 0。'),
      html`<h3>二值图</h3>${choices(p,'binary_metrics',s.boot.metrics)}
        <h3>过滤图</h3>${choices(p,'filter_metrics',s.boot.metrics)}`)}
    ${p.response!=='multiclass' && section('范围变化',
      !binary(p) && p.response!=='ordinal' && hint('数值响应比较两端共同有效像元的数值升降。非零持平、零持平分别统计，数值变化不表示适生区增减。'),
      hint('明确指定配对后仅计算所列方向。默认从 current 指向其他栅格情景。'),
      periods.length >= 2 ? html`<div class="pair-form">
        <label>起点<select id="from">${periods.map(v=>option(v,v,periods[0]))}</select></label>
        <label>终点<select id="to">${periods.map(v=>option(v,v,periods[1]))}</select></label>
        <button class="utility" data-act="add-pair">加入配对</button></div>` : hint('至少需要两个栅格情景。表格预测不参与空间比较。'),
      list(p.range_pairs).map(([a,b],i) => html`<div class="row split"><span>${a} → ${b}</span>
        <button class="link danger" data-act="remove-pair" data-index="${i}">移除</button></div>`))}
    <div class="row end">${s.source ? html`
      <button id="assemble" class="utility" data-act="assemble" ${stack && 'disabled'}>重组并投影</button>
      <button id="project" class="primary" data-act="project">加载归档投影</button>` :
      s.validateOnly ? html`<button class="utility" data-page="models">返回交叉验证设置</button>` :
      html`<button class="primary" id="train" data-act="train">建模并投影</button>`}</div>`;
}

export function normalize(defaults, input, {fresh=false}={}) {
  const p = {...defaults,...input};
  if (!Number.isFinite(p.cv_buffer_km)) p.cv_buffer_km=0;
  if (!Number.isFinite(p.cv_block_km)) p.cv_block_km=0;
  p.tree = {...defaults.tree,...input.tree};
  const inherited=fresh?{
    maxnet_iterations:defaults.parameters?.maxnet_iterations ?? 5000,
    maxnet_restart:defaults.parameters?.maxnet_restart ?? true
  }:legacyMaxnet;
  p.parameters = {maxnet_solver:'native',ann_optimizer:'adam',...defaults.parameters,...inherited,...input.parameters};
  if (!['native','glmnet'].includes(p.parameters.maxnet_solver) || !['adam','nnet'].includes(p.parameters.ann_optimizer)) throw new Error('MAXNET 或 ANN 求解器值无效。');
  if (typeof p.parameters.maxnet_restart!=='boolean') throw new Error('MAXNET 自适应重启必须为 true 或 false。');
  if (Object.hasOwn(p.parameters,'maxnet_iterations') && !validMaxnetLimit(p.parameters.maxnet_iterations)) {
    throw new Error('MAXNET 迭代上限需为 50 至 20,000 之间的整数。');
  }
  for (const key of ['models','layers','table_columns','binary_metrics','filter_metrics','projection_members','range_pairs','ensemble_rules','diagnostic_models','importance_variables','curve_variables']) {
    if (p[key] != null && !Array.isArray(p[key])) throw new Error(key + ' 需要列表。');
    p[key] ??= [];
  }
  for (const key of ['scenarios','prediction_stacks','grid','search','odmap','models_pa']) {
    p[key] ??= {};
    if (typeof p[key] !== 'object' || Array.isArray(p[key])) throw new Error(key + ' 需要对象。');
  }
  for (const [,paths] of [...entries(p.scenarios), ...entries(p.prediction_stacks)]) {
    if (!Array.isArray(paths) || paths.some(path=>typeof path!=='string')) throw new Error('情景或预测栈需要文件路径列表。');
  }
  if (p.range_pairs.some(v=>!Array.isArray(v)||v.length!==2||v.some(k=>typeof k!=='string'))) throw new Error('范围变化配对需要起点和终点。');
  if (p.models.some(v=>typeof v!=='string'||!Object.hasOwn(searchFields,v))) throw new Error('模型名称无法识别。');
  if (p.ensemble_rules.some(v=>!v || typeof v!=='object' || typeof v.method!=='string')) throw new Error('集合规则格式无效。');
  if (entries(p.search).some(([,v])=>!v?.axes || entries(v.axes).some(([,axis])=>!Array.isArray(axis)))) {
    throw new Error('联合调参需要按算法填写候选值列表。');
  }
  if (p.layers.some(path=>typeof path!=='string')) throw new Error('每个栅格都必须使用服务器文件路径。');
  checkFeatures([p.parameters.maxnet_features ?? 'auto',...list(p.search.MAXNET?.axes?.maxnet_features)]);
  if (list(p.search.MAXNET?.axes?.maxnet_iterations).some(n=>!validMaxnetLimit(n))) {
    throw new Error('MAXNET 候选迭代上限需为 50 至 20,000 之间的整数。');
  }
  if (!Object.hasOwn(responses,p.response)) throw new Error('响应类型无法识别。');
  if (p.projection_digits!=null && (!Number.isInteger(p.projection_digits)||p.projection_digits<0||p.projection_digits>9))
    throw new Error('预测副本的小数位数须为 0 至 9 的整数，或留空。');
  if (p.projection_on_0_1000 && p.projection_digits!=null)
    throw new Error('预测副本只能使用一种导出尺度。');
  normalizeAdvanced(p);
  return JSON.parse(JSON.stringify(p));
}

export function changeResponse(p, response, boot) {
  const allowed = list(boot.models[response]);
  Object.assign(p, {response,models:allowed.filter(x=>['GLM','SRE','CTA'].includes(x)).slice(0,2),
    models_pa:{},search:{},grid:{},ensemble_rules:[],selection_metric:null,tuning_metric:null,
    score_threshold:null,chosen_members:[],user_scores:{},min_auc:null,prevalence:null});
  p.weights = binary(p) ? 'balanced' : 'uniform';
  p.ensemble = category(p) ? 'EMmode' : 'EMmean';
  if (!binary(p) && p.dnn_recipe==='cito_matched') p.dnn_recipe='inherit';
  if (response !== 'presence') Object.assign(p,{
    background_sizes:[],pa_repetitions:1,pseudo_absence:'random',reference_sampling:false,
    aggregation:1,priority_masks:[],factor_priority:[],bias_layer:null
  });
  if (!binary(p)) {
    Object.assign(p,{binary_metrics:[],filter_metrics:[],scale_models:false,auto_threshold:false,env_filter:[],env_keep:undefined,env_seed:undefined});
    if (p.cv==='biomod_sample') p.cv='kfold';
  }
  if (!binary(p) && response!=='relative') p.projection_on_0_1000=false;
  if (!['count','abundance'].includes(response)) p.projection_digits=null;
  if (response==='multiclass') p.range_pairs=[];
  if (category(p)) p.climate_groups=[];
  cleared.delete(p);
}

export function updateField(p,el) {
  const key = el.dataset.field;
  const parts = key.split('.');
  const owner = key.startsWith('parameters.glm_tuning.')?p.parameters.glm_tuning:parts.length===1?p:p[parts[0]];
  const field = parts.at(-1);
  if (!owner || ['__proto__','prototype','constructor'].includes(field)) return;
  let value = el.value;
  if (el.type==='checkbox') value=el.checked;
  if (el.type==='number') value = el.value === '' ? null : el.valueAsNumber;
  if (el.dataset.format==='list') value = pieces(value);
  if (el.dataset.format==='optional') value=value.trim() || null;
  if (el.dataset.format==='numbers') {
    value = pieces(value).map(Number);
    el.setCustomValidity(value.some(v=>!Number.isSafeInteger(v) || v<1 || v>100000) ? '请填写 1 至 100000 之间的整数。' : '');
  }
  if (['tuning_metric','selection_metric'].includes(key) && !value) value=null;
  if (['tree.cta_xval','tree.gbm_cv_folds'].includes(key)) el.setCustomValidity(value===1?'请输入 0 关闭，或至少 2 折。':'');
  if (key==='weight_decay') {
    el.setCustomValidity(value!=null && !(value>0)?'权重衰减必须大于 0，或留空。':'');
    const hint=document.getElementById('weight-direction');
    if (hint) hint.hidden=!(value>0 && value<1);
  }
  if (key==='group_diagnostics.curve_points') {
    el.setCustomValidity(value===1?'曲线取值点数应为 0 或 2 至 501。':'');
  }
  if (el.checkValidity()) {
    owner[field]=value;
    if (key==='projection_digits' && value!=null) p.projection_on_0_1000=false;
    if (key==='projection_on_0_1000' && value) p.projection_digits=null;
  }
  if (key==='cv') {
    if (!['random','calibration','biomod_random','biomod_sample','group','grid','user','kfold'].includes(value)) p.cv_buffer_km=0;
    if (value!=='grid') p.cv_block_km=0;
    if (value!=='group') p.cv_group=null;
    if (value!=='calibration') p.calibration_column=null;
    if (value==='grid') p.cv_block_km ||= 50;
  }
  if (key==='weights' && value!=='balanced') p.prevalence=null;
  if (key==='pseudo_absence' && value==='user') p.background_sizes=[];
}

export function addRule(p,boot) {
  const rules = p.ensemble_rules;
  if (rules.length >= 16) throw new Error('最多设置 16 条规则。');
  return ask('添加独立筛选规则',html`
    <label>筛选指标<select name="metric">${metrics(p,boot).map(m=>option(m,m,null))}</select></label>
    <label>集合方法<select name="method">${entries(ensembles(p)).map(([k,v])=>option(k,v,p.ensemble))}</select></label>
    <label>判断方式<select name="mode"><option value="absolute">绝对阈值</option><option value="reference">参考规则</option></select></label>
    <label>阈值或容差<input type="number" step="any" name="threshold" required></label>
    <small>参考规则的阈值或容差必须为非负数。同一指标和方法只能设置一次。</small>`,'加入规则',data=>{
      const rule = Object.fromEntries(data);
      rule.threshold=Number(rule.threshold);
      if (rules.some(v=>v.metric===rule.metric && v.method===rule.method)) throw new Error('该组合已有规则。');
      if ((rule.mode==='reference' || rule.metric==='BIAS') && rule.threshold<0) throw new Error('请填写非负值。');
      return rule;
    });
}

const cleared=new WeakMap();
export function clearSearch(p) {
  cleared.set(p,p.search);
  p.search={};
}
export function undoClear(p) {
  const old=cleared.get(p);
  if (!old || entries(old).some(([name])=>!p.models.includes(name)||p.grid[name]||p.search[name])) {
    throw new Error('算法或候选网格已变化，不能覆盖现有设置。');
  }
  p.search={...old,...p.search};
  cleared.delete(p);
}
const examples = {
  GLM:{ridge:[0.1,1],formula:['simple','quadratic']},
  CTA:{cta_depth:[4,8],cta_min_leaf:[5,10]},
  RF:{trees:[100,200],depth:[6,10]}, RFd:{trees:[100,200],depth:[6,10]},
  GBM:{gbm_depth:[1,2],gbm_shrinkage:[0.05,0.1]},
  XGBOOST:{depth:[3,5],shrinkage:[0.05,0.1]},
  ANN:{ann_units:[4,8],decay:[0.0001,0.0005]},
  MAXNET:{maxnet_features:['L','LQ'],maxnet_penalty:[1,2]},
  MAXENT:{maxent_penalty:[1,2],maxent_iterations:[250,500]}
};
function searchPanel(p,filters) {
  const available=p.models.filter(k=>Object.hasOwn(examples,k)&&!Object.keys(examples[k]).some(key=>inactiveAxis(p,k,key)));
  const vacant=available.filter(k=>!p.search[k] && !p.grid[k]);
  const name=vacant.includes('MAXNET')?'MAXNET':vacant[0];
  const specs=entries(p.search);
  return html`<div class="subpanel stack">
    <h3>联合调参</h3>
    ${select(p,'tuning_metric','调参指标',{'':'自动选择',...titles(filters)})}
    ${specs.map(([model,conf])=>html`<div>
      <b>${model} · ${conf.folds} 折 · 每次外层拟合最多 ${conf.budget} 个候选</b>
      ${entries(conf.axes).map(([key,vals])=>html`<small>${key}　${JSON.stringify(vals)}</small>`)}
      <button class="link danger" data-act="remove-search" data-name="${model}">移除 ${model} 网格</button>
    </div>`)}
    ${!specs.length && hint('尚未定义联合网格。留空时按引擎默认方式调参。')}
    <div class="row">
      <button class="utility" id="edit-search" data-act="tune-grid">编辑候选网格</button>
      ${name && html`<button id="search-example" class="link" data-act="search-example" data-name="${name}">填入 ${name} 示例</button>`}
      ${specs.length>0 && html`<button id="search-clear" class="link danger" data-act="search-clear">清空联合网格</button>`}
      ${cleared.has(p) && html`<button class="link" data-act="undo-clear">撤销清空</button>`}
    </div>
    ${name && hint('示例包含两个参数各两个值，内层三折，共四种组合。只填入所选算法的空网格。')}
  </div>`;
}
export function fillSearch(p,name) {
  if (!p.models.includes(name) || !Object.hasOwn(examples,name) || p.search[name] || p.grid[name]) {
    throw new Error('该算法未选择或已有候选配置，原设置已保留。');
  }
  p.search[name]={axes:JSON.parse(JSON.stringify(examples[name])),budget:4,folds:3};
}
const searchFields = {
  GLM:'ridge formula interactions', SRE:'sre_quantile', CTA:'cta_cp cta_depth cta_min_leaf cta_min_split',
  RF:'trees min_leaf mtry depth',RFd:'trees min_leaf mtry depth',GBM:'trees gbm_depth gbm_min_leaf gbm_shrinkage gbm_subsample',
  XGBOOST:'trees min_leaf mtry depth lambda gamma subsample shrinkage',
  ANN:'ann_units learning_rate decay epochs batch', DNN:'dnn_layers learning_rate decay epochs batch',
  GAM:'smoothing',MARS:'mars_penalty',FDA:'fda_penalty',MAXNET:'maxnet_features maxnet_penalty maxnet_iterations',MAXENT:'maxent_penalty maxent_iterations'
};
export function editGrid(p) {
  if (!p.models.length) throw new Error('请先选择算法。');
  return ask('联合调参',html`${hint('每个外层拟合分别设置内层折数和试验上限。候选值以逗号分隔，留空保留已有配置。要删除整组设置，请使用移除网格。')}
    ${p.models.map(name => {
      const spec = p.search[name] || {};
      if (name==='DNN' && fixedDnn(p)) return hint('DNN 当前使用固定配方，不参与联合调参。');
      return extra(name+(spec.axes?' · 已配置':''),
        grid(...['folds','budget'].map(k => html`<label>${k==='folds' ? '内层折数' : '最多试验数'}
          <input name="${name}.${k}" type="number" min="${k==='folds'?2:1}" max="${k==='folds'?10:64}" required
            value="${spec[k] ?? (k==='folds' ? 3 : 12)}"></label>`)),
        grid(...(searchFields[name] || '').split(' ').filter(Boolean).map(key => {
          const values = spec.axes?.[key];
          return html`<label>${key==='maxnet_features'?'MAXNET 特征类 · maxnet_features':key==='maxnet_iterations'?'MAXNET 迭代上限 · maxnet_iterations':key}<input type="text" name="${name}.axis.${key}" ${inactiveAxis(p,name,key)&&'disabled'}
            placeholder="${key==='maxnet_features'?'L, LQ, LQH, LQPH':key==='maxnet_iterations'?'600, 1200, 2400':key==='formula'?'simple, quadratic':key==='dnn_layers'?'[[16,8],[32,16]]':'输入候选值'}"
            value="${values ? (key==='dnn_layers'? JSON.stringify(values) : values.join(', ')):''}"></label>`;
        })));
    })}`,'应用',data=>{
      const search = {...p.search};
      for (const name of p.models) {
        if (name==='DNN' && fixedDnn(p)) continue;
        const axes = {...p.search[name]?.axes};
        for (const key of (searchFields[name] || '').split(' ').filter(Boolean)) {
          const raw = data.get(name+'.axis.'+key)?.trim();
          if (!raw) continue;
          if (p.grid[name]) throw new Error(name+' 已有单参数网格。请先在完整配置中核对，原值已保留。');
          const vals = key==='maxnet_features' ? pieces(raw).map(v=>v.toLowerCase()==='auto'?'auto':v.toUpperCase()) :
            key==='dnn_layers' ? JSON.parse(raw) : key==='formula' ? pieces(raw) : pieces(raw).map(Number);
          if (key==='maxnet_features') checkFeatures(vals,p.layers.length+p.table_columns.length);
          if (!Array.isArray(vals) || !vals.length || vals.length>64 || vals.some(v=>typeof v==='number' && !Number.isFinite(v)) ||
            new Set(vals.map(v=>JSON.stringify(v))).size!==vals.length) throw new Error(name+' 的 '+key+' 需 1 至 64 个不同的候选值。');
          if (name==='MAXNET' && key==='maxnet_iterations' && vals.some(v=>!validMaxnetLimit(v))) {
            throw new Error('MAXNET 候选迭代上限需为 50 至 20,000 之间的整数。');
          }
          axes[key]=vals;
        }
        if (Object.keys(axes).length) search[name]={...p.search[name],axes,folds:Number(data.get(name+'.folds')),budget:Number(data.get(name+'.budget'))};
      }
      return search;
    },true);
}

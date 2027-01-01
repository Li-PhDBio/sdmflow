import {$,html,paint,option,message,entries,list,pieces,tabular,nameOf,icon,dialog} from './ui.js';
import {api,saveBlob} from './api.js';
import {responses,fileField,scenes} from './forms.js';
import {variables} from './advanced.js';

const defaults={
  algorithm:'maxnet',taxon:null,background_file:null,partitions:'block',orientation:'lat_lon',aggregation:[2],kfolds:5,
  fc:['L','LQ','LQH'],rm:[1],output:'cloglog',validation_bg:'full',abs_auc_diff:true,
  do_clamp:true,clamp_left:null,clamp_right:null,add_presences:true,bioclim_tails:[],tails_grid:[],
  predictions:true,overlap:false,mess:false,mess_maps:false,mess_reference:'occurrences',aicc_domain:'auto',
  curve_type:1,curve_expansion:0.025,
  rank_by:'auto',null_iterations:0,null_candidate:null,remove_duplicates:true,na_rm:true
};
export const algorithms={maxnet:'Maxnet','maxent.jar':'Maxent · Java',bioclim:'BIOCLIM'};
export const partitions={
  block:'地理四分区',checkerboard1:'棋盘分区 · 单尺度',checkerboard2:'棋盘分区 · 双尺度',
  randomkfold:'随机 K 折',jackknife:'留一法',user:'自定义组号',testing:'独立发生点测试',none:'不分区'
};
export const criteria={
  auto:'自动',aicc:'AICc',auc_val:'验证 AUC',auc_diff:'训练与验证 AUC 差',or_10p:'10% 阈值遗漏率',
  or_mtp:'最低训练阈值遗漏率',cbi_val:'验证 CBI',auc_train:'训练 AUC'
};
const validationPartition=mode=>['block','checkerboard1','checkerboard2','user'].includes(mode);
const checker=mode=>['checkerboard1','checkerboard2'].includes(mode);
const unique=items=>new Set(items).size===items.length;
const integer=n=>Number.isSafeInteger(n);
const missing=val=>val==null || val==='';
const available=s=>list(s.boot.models?.binary).includes('MAXENT');
const read=p=>({...defaults,...p.enmeval});
const issue=text=>{throw new Error(text);};

export function normalizeEnm(p) {
  if (p.enmeval==null) return;
  if (typeof p.enmeval!=='object'||Array.isArray(p.enmeval)) issue('ENMeval 设置需要一个对象。');
  const q=read(p);
  if (q.partitions==='checkerboard') q.partitions=q.aggregation?.length===2?'checkerboard2':'checkerboard1';
  for (const key of ['fc','rm','aggregation','bioclim_tails','tails_grid']) {
    if (!Array.isArray(q[key])) issue('ENMeval '+key+' 需要列表。');
  }
  if (q.tails_grid.some(r=>!Array.isArray(r))) issue('BIOCLIM 候选需要二维数组。');
  for (const key of ['clamp_left','clamp_right']) {
    if (q[key]!=null && !Array.isArray(q[key])) issue(key+' 需要变量名列表或 null。');
  }
  p.enmeval=q;
}

function checkGrid(q,vars) {
  if (q.algorithm==='bioclim') {
    if (q.bioclim_tails.length && q.tails_grid.length) issue('只填一种 BIOCLIM 方案。多方案时请清空单方案。');
    const raw=q.tails_grid.length?q.tails_grid:[q.bioclim_tails];
    if (raw.length>64) issue('最多可比较 64 个候选。');
    const grid=raw.map(row=>!row.length?vars.map(()=>0):row.length===1?vars.map(()=>row[0]):row);
    if (grid.some(row=>row.length!==vars.length||row.some(v=>![-1,0,1].includes(v)))) {
      issue('尾部方案请填一个值或每变量一个值，只能使用 −1、0、1。');
    }
    if (!unique(grid.map(r=>r.join(',')))) issue('BIOCLIM 的尾部组合不能重复。');
    return grid.map((r,i)=>[i+1,r.join(', ')]);
  }
  if (!q.fc.length || !q.rm.length || q.fc.length*q.rm.length>64) issue('特征类和正则化倍数的组合数须为 1 至 64。');
  if (q.fc.some(v=>!v || !/^L?Q?H?P?T?$/.test(v)) || !unique(q.fc)) issue('特征类按 LQHPT 顺序填写，组合不可重复。');
  if (q.rm.some(v=>!Number.isFinite(v) || v<=0) || !unique(q.rm)) issue('正则化倍数必须为不重复的正数。');
  return q.rm.flatMap((rm,j)=>q.fc.map((fc,i)=>[j*q.fc.length+i+1,fc,rm]));
}

function rankOptions(q) {
  const values={...criteria};
  if (q.algorithm==='bioclim'||q.aicc_domain==='none') delete values.aicc;
  if (q.partitions==='jackknife') delete values.cbi_val;
  if (q.partitions==='none') for (const key of ['auc_val','auc_diff','cbi_val','or_10p','or_mtp']) delete values[key];
  return values;
}

function canMapMess(p,q) {
  return q.mess && p.layers.length>0 && !['none','jackknife'].includes(q.partitions) &&
    !(q.mess_reference==='background' && ['randomkfold','testing'].includes(q.partitions));
}
const useEvaluation=(s,q)=>q.partitions==='testing' ||
  q.partitions==='user' && s.editor.enmeval_user_evaluation===true;
const biased=(p,q)=>!!p.bias_layer && p.response==='presence' && !q.background_file;

function checkOptions(s,q,vars,grid) {
  const p=s.project;
  if (!Object.hasOwn(algorithms,q.algorithm)||!Object.hasOwn(partitions,q.partitions)) issue('请核对算法和分区方法。');
  if (q.algorithm==='maxent.jar' && !available(s)) issue('当前服务器没有可用的 Java Maxent 组件。请选择 Maxnet 或 BIOCLIM。');
  if (!['presence','binary'].includes(p.response)) issue('请在工程数据中选择出现点与背景，或含 1/0 记录的二元响应。');
  if (!p.observations || !vars.length) issue('请先添加记录表和环境变量。');
  if (q.background_file && (q.background_file===p.observations || useEvaluation(s,q) && q.background_file===p.evaluation)) {
    issue('背景、发生和测试数据需要使用不同的 CSV 文件。');
  }
  if (q.taxon!=null && (typeof q.taxon!=='string'||!q.taxon.trim()||new TextEncoder().encode(q.taxon).length>512))
    issue('请填写有效物种名，最长 512 字节。');
  if (useEvaluation(s,q) && !p.evaluation) issue(q.partitions==='user'?'请添加带 fold 组号的独立验证发生表。':'独立测试需要单独的发生点表。');
  if (useEvaluation(s,q) && p.evaluation===p.observations) issue('验证表应独立于训练发生表。');
  if (biased(p,q) && q.algorithm!=='bioclim' && (q.aicc_domain==='background' || !p.layers.length && q.aicc_domain==='auto'))
    issue('调查强度抽样不能作为等权背景域。请使用环境栅格计算 AICc，或选择不计算。');
  if (q.partitions==='randomkfold' && !(integer(q.kfolds)&&q.kfolds>=2&&q.kfolds<=100)) issue('随机分折须为 2 至 100 的整数。');
  if (checker(q.partitions)) {
    if (!p.layers.length) issue('棋盘分区需要环境栅格行列号。表格模式可使用地理分区、随机分折或自定义组号。');
    const n=q.partitions==='checkerboard2'?2:1;
    if (q.aggregation.length!==n || q.aggregation.some(v=>!integer(v)||v<1)) issue('当前棋盘分区需要 '+n+' 个正整数聚合尺度。');
  }
  if (q.validation_bg==='partition'&&!validationPartition(q.partitions)) issue('该分区只支持完整背景。');
  if (!q.background_file && q.partitions==='user' && q.validation_bg==='partition' && p.response==='presence' && p.pseudo_absence!=='user') {
    issue('使用自定义分区背景时，请提供含 fold 组号的背景记录。');
  }
  if (q.algorithm==='bioclim' && p.categorical.length) issue('BIOCLIM 仅接受连续预测变量。');
  if (q.do_clamp) for (const key of ['clamp_left','clamp_right']) {
    const values=list(q[key]);
    if (!unique(values)||values.some(v=>!vars.includes(v)||p.categorical.includes(v))) issue('限幅应选择有效、不重复的连续变量。');
  }
  if (q.algorithm!=='bioclim'&&q.output==='link'&&q.overlap) issue('重叠度需要非负预测值，请更换 link 输出尺度。');
  if (!p.layers.length && q.aicc_domain==='raster' && q.algorithm!=='bioclim') issue('使用栅格计算 AICc 需要当前环境图层。');
  if (q.mess && vars.every(v=>p.categorical.includes(v))) issue('MESS 至少需要一个连续环境变量。');
  if (![1,2].includes(q.curve_type)||!Number.isFinite(q.curve_expansion)||q.curve_expansion<0||q.curve_expansion>.5) {
    issue('请检查响应曲线类型及扩展比例，比例须为 0 至 0.5。');
  }
  if (!Object.hasOwn(rankOptions(q),q.rank_by)) issue('此设计不支持当前排序指标，请重新选择。');
  if (!(integer(q.null_iterations) && (q.null_iterations===0 || q.null_iterations>=2 && q.null_iterations<=999))) {
    issue('零模型重复次数需设为 0 或 2 至 999。');
  }
  if (q.null_iterations && q.null_candidate!=null && !(integer(q.null_candidate)&&q.null_candidate>=1&&q.null_candidate<=grid.length)) {
    issue('零模型候选编号超出候选范围。');
  }
}

export function enmRequest(s) {
  const p=s.project,q=read(p),names=variables(p);
  const grid=checkGrid(q,names);
  checkOptions(s,q,names,grid);
  if (q.algorithm==='bioclim') q.aicc_domain='none';
  if (!q.do_clamp) q.clamp_left=q.clamp_right=null;
  if (!canMapMess(p,q)) q.mess_maps=false;
  if (!q.null_iterations) q.null_candidate=null;
  // A request is a snapshot. Shared weights and independent tables are never edited here.
  const project={...p,weights:'uniform',prevalence:null,evaluation:useEvaluation(s,q)?p.evaluation:null,enmeval:q};
  delete project.biomod;
  delete project.projection_on_0_1000;
  delete project.projection_digits;
  if (q.algorithm==='maxent.jar') project.workers=1;
  if (q.background_file) {
    for (const key of ['bias_layer','priority_masks','factor_priority','reference_sampling','aggregation','pseudo_absence','background','background_sizes','pa_seed']) delete project[key];
  }
  return project;
}

function tailRow(raw) {
  const row=raw.map(v=>typeof v==='string'?Number(v.trim()):v);
  if (row.some((v,i)=>raw[i]==='' || ![-1,0,1].includes(v))) issue('尾部值只能使用 −1、0 和 1。');
  return row;
}
function readInput(el) {
  const key=el.dataset.enm;
  if (el.type==='checkbox') return el.checked;
  const raw=el.value.trim();
  if (key==='taxon') return raw || null;
  if (key==='curve_type') return Number(raw);
  if (key==='curve_expansion') {
    if (!Number.isFinite(el.valueAsNumber)||!el.validity.valid) issue('扩展比例需填写 0 至 0.5 的小数。');
    return el.valueAsNumber;
  }
  if (el.type==='number') {
    if (key==='null_candidate' && !raw && !el.validity.badInput) return null;
    if (!integer(el.valueAsNumber) || el.validity.badInput || !el.validity.valid) issue('请填写有效范围内的整数。');
    return el.valueAsNumber;
  }
  if (key==='tails_grid') {
    if (!raw) return [];
    if (raw.startsWith('[')) {
      let matrix;
      try {matrix=JSON.parse(raw);} catch {issue('请每行填写一组尾部值，或输入二维 JSON 数组。');}
      if (!Array.isArray(matrix)||matrix.some(row=>!Array.isArray(row))) issue('候选网格应为二维数组。');
      return matrix.map(tailRow);
    }
    return raw.split(/[\n;；]/).filter(line=>line.trim()).map(line=>tailRow(pieces(line)));
  }
  if (key==='bioclim_tails') return tailRow(pieces(raw));
  if (key==='fc') {
    const values=pieces(raw).map(token=>token.toUpperCase());
    if (!values.length || values.some(token=>!/^L?Q?H?P?T?$/.test(token))) issue('请按 LQHPT 的顺序填写特征组合。');
    return values;
  }
  if (key==='aggregation'||key==='rm') {
    const values=pieces(raw).map(Number);
    if (!values.length || values.some(v=>!Number.isFinite(v)||v<=0||key==='aggregation'&&!integer(v))) {
      issue(key==='rm'?'请填写正的正则化倍数。':'请填写正整数聚合尺度。');
    }
    return values;
  }
  if (key==='clamp_left'||key==='clamp_right') return raw==='[]'?[]:raw?pieces(raw):null;
  return raw;
}

export function updateEnm(p,el) {
  const key=el.dataset.enm;
  el.setCustomValidity('');
  const q=read(p);
  try {
    if (!Object.hasOwn(defaults,key)) issue('无法识别此设置。');
    q[key]=readInput(el);
    if (key==='partitions') {
      if (!validationPartition(q.partitions)) q.validation_bg='full';
      if (q.partitions==='checkerboard1') q.aggregation=[q.aggregation[0]??2];
      if (q.partitions==='checkerboard2') q.aggregation=[q.aggregation[0]??2,q.aggregation[1]??2];
    }
    if (['algorithm','partitions','aicc_domain'].includes(key) && !Object.hasOwn(rankOptions(q),q.rank_by)) q.rank_by='auto';
    p.enmeval=q;
    return true;
  } catch(e) {el.setCustomValidity(e.message);return false;}
}

const names=items=>Object.fromEntries(items.map(item=>[item,item]));
function selector(q,key,title,values,unavailable='') {
  const disabled=Array.isArray(unavailable)?unavailable:[unavailable];
  return html`<label>${title}<select id="enm-${key}" data-enm="${key}">
    ${entries(values).map(([k,v])=>html`<option value="${k}" ${k===String(q[key])&&'selected'} ${disabled.includes(k)&&'disabled'}>
      ${v}${disabled.includes(k)?(key==='algorithm'?'（组件不可用）':'（不适用）'):''}</option>`)}
  </select></label>`;
}
const toggle=(q,key,title)=>html`<label class="check"><input id="enm-${key}" type="checkbox"
  data-enm="${key}" ${q[key]&&'checked'}>${title}</label>`;
const countField=(q,key,title,min,max,optional=false)=>html`<label>${title}<input type="number" step="1"
  data-enm="${key}" id="enm-${key}" min="${min}" max="${max}" value="${q[key]}" ${!optional&&'required'}></label>`;
function multi(q,key,title,example='') {
  const value=q[key];
  const limited=key.startsWith('clamp_');
  return html`<label>${title}<input type="text" id="enm-${key}" data-enm="${key}" autocomplete="off"
    value="${limited && Array.isArray(value) && !value.length ? '[]' : list(value).join(', ')}" placeholder="${example}"></label>`;
}

function inputs(s,q) {
  const p=s.project,vars=variables(p);
  return html`<section class="panel stack">
    <div class="row split"><h2>当前工程输入</h2><button class="link" data-page="data">编辑工程数据 ${icon('next')}</button></div>
    ${fileField(p,'observations','每张表仅一个物种')}
    <label>物种名（可选）<input id="enm-taxon" data-enm="taxon" value="${q.taxon}" maxlength="512" placeholder="缺少 species 列时在此补充"></label>
    <small>表中已有 species 列时，名称必须与这里的输入一致。</small>
    ${fileField(q,'background_file','可选，使用与发生记录相同的环境变量列或经纬度列')}
    ${q.background_file ? message('已使用独立背景表，自动抽样不参与本任务。发生表可省略响应列，不能混入 0。背景表不能含发生记录。'):
      p.response==='presence'?message('按工程的出现点与背景配置抽样。分区和候选设置在本页独立指定。'):
      p.response==='binary'?message('本任务将 1 视为发生记录、0 视为背景点。请确认这与采样设计相符。','warn'):
      message('只支持出现点与背景或实测有无，请回到工程数据调整响应类型。','warn')}
    <div><b>${p.table_columns.length?'表格变量':'环境图层'} · ${vars.length}</b>
      <small>${vars.length ? vars.join('、') : '尚未选择环境预测变量。'}</small>
      ${p.categorical.length>0&&html`<small>分类变量 · ${p.categorical.join('、')}</small>`}
    </div>
    <div class="row split"><small>随机种子 ${p.seed}${!q.background_file && p.response==='presence'?' · 背景配置 '+p.background+' 点':''}</small>
      ${!q.background_file && html`<button class="link" data-page="sampling">采样设置</button>`}</div>
    <small>按等权计算，不使用集合建模的权重或目标比例。工程中的原设置保留。</small>
  </section>`;
}

function partitionForm(s,q) {
  const p=s.project,mode=q.partitions;
  return html`<section class="panel stack">
    <h2>校准与验证</h2>
    <div class="fields">
      ${selector(q,'partitions','分区方法',partitions)}
      ${mode==='block' && selector(q,'orientation','先分轴与再分轴',{
        lat_lon:'纬度 → 经度',lon_lat:'经度 → 纬度',lat_lat:'纬度 → 纬度',lon_lon:'经度 → 经度'})}
      ${checker(mode) && multi(q,'aggregation','棋盘聚合尺度',mode==='checkerboard2'?'2, 2':'2')}
      ${mode==='randomkfold' && countField(q,'kfolds','验证折数',2,100)}
      ${selector(q,'validation_bg','验证背景',validationPartition(mode)?
        {full:'全部背景',partition:'仅对应分区的背景'}:{full:'全部背景'})}
    </div>
    ${checker(mode) && html`<small>${mode==='checkerboard2'?'填写两个正整数，用逗号分隔。':'填写一个正整数。'}请核对栅格分辨率与空间覆盖。</small>`}
    ${mode==='user' && message('使用 fold 列，发生记录组号从 1 开始。背景点可以用 0 表示共享。选择分区背景时，每个发生组都需要对应背景。')}
    ${mode==='user' && html`<label class="check"><input type="checkbox" id="enm-user-evaluation"
      ${s.editor.enmeval_user_evaluation===true&&'checked'}>使用独立的分组验证发生表</label>`}
    ${useEvaluation(s,q) ? fileField(p,'evaluation',mode==='user'?
      '只含发生点，须独立于训练记录。fold 列应与训练分组一致，每组至少一条。':'仅含独立发生点，使用与训练数据一致的变量和物种') :
      p.evaluation && html`<small>当前分区不使用工程内的独立评估表 ${nameOf(p.evaluation)}，草稿保留该表。</small>`}
    ${!validationPartition(mode) && html`<small>当前分区仅使用完整背景进行验证。</small>`}
    ${mode==='none' && message('不划分验证集，只报告训练表现和可用的复杂度指标。')}
    ${toggle(q,'abs_auc_diff','按绝对值计算训练与验证 AUC 差')}
    ${toggle(q,'remove_duplicates','移除重复发生点（栅格按像元核对）')}
    ${toggle(q,'na_rm','排除预测变量缺失的记录')}
  </section>`;
}

function candidates(s,q) {
  const bio=q.algorithm==='bioclim';
  const domain={auto:'自动',raster:'环境栅格',background:'背景样本',none:'不计算'};
  return html`<section class="panel stack">
    <h2>算法与候选</h2>
    <div class="fields">
      ${selector(q,'algorithm','拟合算法',algorithms,available(s)?'':'maxent.jar')}
      ${!bio && selector(q,'output','预测尺度',names(['cloglog','logistic','exponential','raw','link']))}
    </div>
    ${bio ? html`<small>仅支持连续变量。按变量顺序指定尾部惩罚，−1 为低值、0 为双尾、1 为高值。单个数应用于所有变量，留空默认全 0。单方案和多方案二选一。</small>
      ${multi(q,'bioclim_tails','单方案尾部取值','例如 0, 1, -1')}
      <label>多方案候选，每行一组<textarea id="enm-tails_grid" data-enm="tails_grid" rows="3" spellcheck="false"
        placeholder="0, 0, 0&#10;-1, 0, 1">${q.tails_grid.map(row=>row.join(', ')).join('\n')}</textarea></label>` :
    html`<div class="fields">
      ${multi(q,'fc','特征组合（FC）','L, LQ, LQH')}
      ${multi(q,'rm','正则化倍数（RM）','0.5, 1, 2')}
    </div>
    <small>按 L、Q、H、P、T 排列线性、二次、铰链、乘积和阈值特征。各组以逗号分隔。固定 RM 时依次遍历 FC，最多 64 个候选。</small>
    ${toggle(q,'add_presences','将未包含的发生记录加入背景')}
    ${selector(q,'aicc_domain','AICc 计算域',domain,[
      !s.project.layers.length&&'raster',biased(s.project,q)&&'background'
    ])}
    ${biased(s.project,q) && message('自动背景使用了调查强度图，不能代表等权背景域。建议选环境栅格或不计算 AICc。','warn')}`}
    <div class="fields">${selector(q,'rank_by','候选排序依据',rankOptions(q))}
      <label>候选并行上限<input type="number" id="enm-workers" data-field="workers" min="1" max="8" step="1"
        required value="${q.algorithm==='maxent.jar'?1:s.project.workers}" ${q.algorithm==='maxent.jar'&&'disabled'}></label>
    </div><small>${q.algorithm==='maxent.jar'?'Java Maxent 固定串行，保留工程中的并行设置。':'上限与工程共用，服务器会根据内存缩减并行数。'}</small>
    <small>只推荐完成全部所需分折的候选。自动优先按 AICc 排序，无法计算时按验证 AUC 排序，无分区时按训练 AUC 排序。AICc 权重涵盖所有可计算的全量模型。</small>
  </section>`;
}

function outputs(p,q) {
  return html`<section class="panel stack">
    <h2>预测与诊断</h2>
    ${toggle(q,'predictions','保存候选预测')}
    ${toggle(q,'overlap','比较候选预测重叠度')}
    ${toggle(q,'mess','计算多元环境相似性（MESS）')}
    ${q.mess && html`${selector(q,'mess_reference','MESS 参照',{occurrences:'发生记录',background:'背景样本'})}
      <small>有可用分区时展示区外样本的相似性直方图。负值表示至少一项环境变量超出参照范围。</small>
      ${canMapMess(p,q)?toggle(q,'mess_maps','追加各分区的 MESS 地图'):
      html`<small>逐区制图需要环境栅格和已分区的参照样本，留一法不支持。</small>`}`}
    <details class="extra"><summary>响应曲线</summary><div class="fields">
      ${selector(q,'curve_type','曲线计算方式',{1:'固定其他变量',2:'逐条预测后取均值'})}
      <label>变量范围扩展比例<input id="enm-curve_expansion" data-enm="curve_expansion"
        type="number" min="0" max="0.5" step="any" required value="${q.curve_expansion}"></label></div>
      <small>连续变量范围向两端各扩展 0 至 0.5，默认 0.025。逐条预测使用全部发生点和背景点，计算耗时较长。</small>
    </details>
    ${toggle(q,'do_clamp','将预测变量限制在训练范围内')}
    ${q.do_clamp && html`<details class="extra"><summary>按变量设置限幅方向</summary>
      <div class="fields">
        ${multi(q,'clamp_left','下界限幅变量','留空表示全部连续变量')}
        ${multi(q,'clamp_right','上界限幅变量','留空表示全部连续变量')}
      </div><small>按变量名填写，用逗号分隔。输入 [] 表示该方向不限制任何变量。</small>
    </details>`}
    <details class="extra"><summary>Maxent 系数查看器</summary>
      <small>核对已有 .lambdas 文件中的特征与常量，解析结果不用于训练。</small>
      <button type="button" class="link" id="enm-lambdas" data-act="lambdas">查看本机系数文件 ${icon('next')}</button>
    </details>
    <details class="extra"><summary>零模型检验${q.null_iterations>0?' · '+q.null_iterations+' 次':''}</summary>
      <div class="fields">${countField(q,'null_iterations','重复次数',0,999)}
        ${countField(q,'null_candidate','候选编号（可选）',1,64,true)}</div>
      <small>0 表示关闭。启用时填写 2 至 999 次，候选编号从 1 开始，留空使用入选候选。重复检验会增加计算时间。</small>
    </details>
  </section>`;
}
export function enmForm(s) {
  const p=s.project,q=read(p);
  return html`<div class="work-grid" id="enm-page">
    <div class="stack">${inputs(s,q)}${partitionForm(s,q)}${candidates(s,q)}
      ${outputs(p,q)}${scenes(p,'scenarios','共享投影情景','当前工程中已有的环境情景将一同保留。新增或移除会同步修改工程草稿。')}
    </div>
    <aside class="panel stack" id="enm-inspector"><h2>运行计划</h2>
      <div id="enm-plan" aria-live="polite"></div>
      <button type="button" id="enmeval-run" class="primary" data-act="enmeval">开始 ENMeval</button>
      <button type="button" data-act="raw" class="link">完整工程配置</button>
    </aside>
  </div>`;
}

export function refreshPlan(s,busy) {
  const target=$('#enm-plan'),button=$('#enmeval-run');
  if (!target||!button) return;
  const q=read(s.project),bio=q.algorithm==='bioclim',vars=variables(s.project);
  let grid=[],problem='';
  const open=$('details',target)?.open;
  const nullChoice=$('#enm-null_candidate');
  if (nullChoice) nullChoice.disabled=!q.null_iterations;
  try {
    const bad=$('#enm-page :invalid');
    if (bad) issue(bad.validationMessage);
    grid=checkGrid(q,vars);
    checkOptions(s,q,vars,grid);
  } catch(error) {problem=error.message;}
  button.disabled=busy || !!problem;
  const props=[['响应类型',responses[s.project.response]],['算法',algorithms[q.algorithm]],['分区',partitions[q.partitions]],
    ['候选数',grid.length||'—'],['排序',criteria[q.rank_by]],['情景数',entries(s.project.scenarios).length]];
  paint(target,html`<div class="stack"><dl class="properties">${props.map(([k,v])=>html`<div><dt>${k}</dt><dd>${v}</dd></div>`)}</dl>
    ${problem && message(problem,'warn')}
    ${grid.length>0 && html`<details class="extra" ${open&&'open'}><summary>核对候选编号</summary>
      ${tabular(bio?['编号','尾部方案']:['编号','FC','RM'],grid)}</details>`}</div>`);
}

export function viewLambdas() {
  const modal=dialog('Maxent 系数',html`
    <label>选择 .lambdas 纯文本文件<input type="file" id="lambda-file" accept=".lambdas"></label>
    <small>仅支持 1 MiB 以内的 UTF-8 文本。点击解析后仅将正文交给当前服务器，不执行表达式、不导入模型。分类和阈值特征以解析后的形式展示。</small>
    <div><button type="button" class="utility" id="lambda-read" disabled>解析系数</button></div>
    <div id="lambda-results" class="stack" aria-live="polite"></div>`,'关闭',true);
  const input=$('#lambda-file',modal),read=$('#lambda-read',modal),out=$('#lambda-results',modal);
  $('footer [data-dismiss]',modal).hidden=true;
  let active;
  modal.onclose=()=>active?.abort();
  input.onchange=()=>{
    active?.abort();
    read.disabled=true;
    out.replaceChildren();
    const file=input.files[0];
    if (!file) return;
    if (!/\.lambdas$/i.test(file.name) || !file.size || file.size>1048576)
      return paint(out,message('请选择非空且不超过 1 MiB 的 .lambdas 文件。','warn'));
    read.disabled=false;
  };
  read.onclick=async()=>{
    const file=input.files[0],controller=new AbortController();
    active=controller;
    read.disabled=true;
    paint(out,message('正在解析系数…'));
    try {
      if (!file || !file.size || file.size>1048576 || !/\.lambdas$/i.test(file.name)) throw new Error('请检查文件类型与大小。');
      const text=new TextDecoder('utf-8',{fatal:true,ignoreBOM:true}).decode(await file.arrayBuffer());
      if (controller.signal.aborted) return;
      if (text.includes('\0')) throw new Error('文件不是纯文本，请使用原始的 UTF-8 系数文件。');
      const result=await api('enmeval/lambdas',{method:'POST',json:{text},signal:controller.signal});
      if (!modal.open || controller.signal.aborted) return;
      const rows=list(result.lambdas);
      paint(out,html`<div class="row split"><b>特征 · ${rows.length} 项</b>
        <button type="button" id="lambda-json" class="utility">${icon('download')} 下载解析结果</button></div>
        ${tabular(['常量','值'],['linearPredictorNormalizer','densityNormalizer','numBackgroundPoints','entropy'].map(k=>[k,result[k]]))}
        <div id="lambda-rows"></div><div class="row end"><button id="lambda-prev" type="button" class="link">上一页</button>
          <small id="lambda-page"></small><button id="lambda-next" type="button" class="link">下一页</button></div>`);
      let index=0;
      const prev=$('#lambda-prev',out),next=$('#lambda-next',out);
      function draw() {
        paint($('#lambda-rows',out),rows.length?tabular(['特征','变量','类型','权重 λ','最小值','最大值'],
          rows.slice(index,index+100).map(v=>[v.feature,v.var,v.type,v.lambda,v.min,v.max])):message('此文件中未找到有效特征。'));
        prev.disabled=index===0;
        next.disabled=index+100>=rows.length;
        prev.parentElement.hidden=rows.length<=100;
        $('#lambda-page',out).textContent=(index+1)+'–'+Math.min(index+100,rows.length)+' / '+rows.length;
      }
      prev.onclick=()=>{index-=100;draw();};
      next.onclick=()=>{index+=100;draw();};
      $('#lambda-json',out).onclick=()=>saveBlob('Maxent-features.json',[JSON.stringify(result,null,2)],'application/json');
      draw();
    } catch(error) {
      if (!controller.signal.aborted && modal.open) paint(out,message(error instanceof TypeError?'请检查文件编码，需使用 UTF-8 纯文本。':error.message,'bad'));
    } finally {if (!controller.signal.aborted) read.disabled=false;}
  };
}

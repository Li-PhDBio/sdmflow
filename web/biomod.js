import {$,html,paint,entries,list,pieces,nameOf,message,option,tabular,ask} from './ui.js';
import {api,query} from './api.js';
import {chooseFiles} from './files.js';

const tools={statistics:'评分与阈值',range:'范围变化',sample:'二元分层抽样',sre:'SRE 环境包络'};
const operations={
  bm_FindOptimStat:'搜索最优阈值与评分',bm_CalculateStatBin:'按固定阈值评分',
  bm_CalculateStatAbun:'数值与分类评分',bm_BinaryTransformation:'二值或过滤转换'
};
const simple=['TSS','KAPPA','ACCURACY','POD','FAR','POFD','SR','BIAS','OR','ORSS','CSI','ETS'];
const extra=['AUCroc','AUCprg','MPA','BOYCE'];
const numeric=['RMSE','MAE','MSE','Max_error','Rsquared','Rsquared_aj'];
const classes=['Accuracy','Precision','Recall','F1'];
const bases={binary:'二元有无',ordinal:'有序等级',numeric:'非负数值'};
const [search,direct,abundance,transform]=Object.keys(operations);
const supportsRaster=d=>d.tool==='range' || d.tool==='statistics'&&d.operation===transform;
const raster=d=>supportsRaster(d)&&d.source==='raster';
const settings=d=>d.methods[d.operation];
const has=(items,set)=>items.some(v=>set.includes(v));
const validName=name=>typeof name==='string' && !!name && !/^[=+\-@]|[\u0000-\u001f]/.test(name);
const issue=msg=>{throw new Error(msg);};

function defaults(op) {
  return {operation:op,metrics:op===transform?[]:op===abundance?['RMSE','MAE']:['TSS','KAPPA'],
    nb_thresh:100,threshold:null,mpa_perc:.9,k:null,levels:[],do_filtering:false};
}
function draft(s) {
  if (s.bm) return s.bm;
  const p=s.project,q=p.biomod || {},saved=s.editor.biomod;
  const method=q.settings?.operation || search;
  const methods=Object.fromEntries(Object.keys(operations).map(key=>{
    const old=saved?.methods?.[key] || (method===key?q.settings:null);
    const base=defaults(key);
    for (const k of Object.keys(base)) if (old && Object.hasOwn(old,k)) base[k]=old[k];
    base.operation=key;
    for (const k of ['levels','metrics']) base[k]=list(base[k]);
    if (!saved && !base.metrics.length && key!==transform) base.metrics=[key===abundance?'RMSE':'TSS'];
    return [key,base];
  }));
  const src=saved || {};
  const initial={
    tool:src.tool ?? q.tool ?? 'statistics',operation:src.operation ?? method,
    csv:src.csv ?? p.observations ?? '',layers:list(src.layers ?? (p.biomod?p.layers:[])),
    source:src.source ?? (p.biomod && p.layers.length && !p.observations?'raster':'csv'),
    observed:src.observed ?? q.observed ?? 'obs',predicted:src.predicted ?? q.predicted ?? 'fit',
    basis:src.basis ?? q.basis ?? 'binary',current:list(src.current ?? q.current),future:list(src.future ?? q.future),
    range_cut:src.range_cut ?? q.threshold ?? null,seed:src.seed ?? p.seed,ratio:src.ratio ?? q.ratio ?? .7,
    columns:list(src.columns ?? p.table_columns),quantile:src.quantile ?? (p.biomod?p.sre_quantile:null) ?? .025,
    scenarios:Object.fromEntries(entries(src.scenarios ?? (q.tool==='sre'?p.scenarios:{})).filter(([,v])=>Array.isArray(v))),
    methods
  };
  if (!Object.hasOwn(tools,initial.tool)) initial.tool='statistics';
  if (!Object.hasOwn(operations,initial.operation)) initial.operation=search;
  return s.bm=initial;
}

function options(d) {
  const {tool,basis,ratio,current,future}=d;
  const observed=raster(d)?'':d.observed;
  if (tool==='sample') return {tool,observed,ratio};
  if (tool==='sre') return {tool,observed};
  if (tool==='range') return {tool,basis,current:raster(d)?[]:current,future:raster(d)?[]:future,
    threshold:basis==='binary'?d.range_cut:null};
  const cfg={...settings(d)};
  if (!cfg.metrics.includes('Rsquared_aj')) cfg.k=null;
  if (!has(cfg.metrics,classes)) cfg.levels=[];
  return {tool,observed:d.operation===transform?'':observed,predicted:raster(d)?'':d.predicted,settings:cfg};
}

export function rememberBiomod(s) {
  const d=draft(s);
  s.editor.biomod=d;
  s.project.biomod=options(d);
  if (s.editor.stages?.biomod) s.editor.stale=[...new Set([...list(s.editor.stale),'biomod'])];
}

export function biomodRequest(s) {
  const d=draft(s),b=options(d),grid=raster(d);
  if (grid) {
    if (!d.layers.length || d.layers.length>64 || b.tool==='range' && d.layers.length<2)
      issue(b.tool==='range'?'请选择一张基期和至少一张对照期栅格，合计不超过 64 张。':'请选择 1 至 64 张栅格。');
  } else if (!d.csv) issue('请先选择 CSV 文件。');
  const p={observations:grid?'':d.csv,biomod:b};
  if (grid) p.layers=d.layers;
  const check=names=>{
    if (!names.every(validName)) issue('请填写有效的列名。');
    const headers=s.bmPreview?.path===d.csv?s.bmPreview.headers:null;
    const missing=headers && names.filter(n=>!headers.includes(n));
    if (missing?.length) issue('在表头中找不到列 '+missing.join('、')+'。');
  };
  if (b.tool==='sample') {
    check([b.observed]);
    if (!(d.ratio>0 && d.ratio<1)) issue('训练比例需大于 0 且小于 1。');
    p.seed=d.seed;
  } else if (b.tool==='sre') {
    if (!d.columns.length || d.columns.length>24 || new Set(d.columns).size!==d.columns.length)
      issue('请选择 1 至 24 个不同的连续变量。');
    if (d.columns.includes(b.observed)) issue('响应列不能用作环境变量。');
    if (entries(d.scenarios).length>64 || entries(d.scenarios).some(([,paths])=>!paths.length || paths.length>64))
      issue('最多可添加 64 个情景，每个情景包含 1 至 64 个文件。');
    if (!(d.quantile>=0 && d.quantile<.5)) issue('分位数范围从 0 开始，不含 0.5。');
    check([...d.columns,...(b.observed?[b.observed]:[])]);
    Object.assign(p,{table_columns:d.columns,sre_quantile:d.quantile,scenarios:d.scenarios});
  } else if (b.tool==='range' && !grid) {
    if (!b.current.length || !b.future.length || b.future.length>64 ||
        b.current.length!==1 && b.current.length!==b.future.length)
      issue('基期应为一列或与对照期列数相同，对照期最多 64 列。');
    check([...b.current,...b.future]);
    const pairs=b.future.map((name,i)=>JSON.stringify([b.current[i%b.current.length],name]));
    if (new Set(pairs).size!==pairs.length) issue('比较配对有重复。');
  } else if (b.tool==='statistics') {
    const {metrics,threshold,k,operation:op}=b.settings;
    if (!grid) check(op===transform?[b.predicted]:[b.observed,b.predicted]);
    if (op!==transform && b.predicted===b.observed) issue('预测和观测需使用不同的列。');
    if (op!==transform && !metrics.length) issue('请至少勾选一个指标。');
    if (metrics.includes('Rsquared_aj') && k==null) issue('请指定调整后 R² 的环境变量数 k。');
    const cuts=threshold==null?[]:Array.isArray(threshold)?threshold:[threshold];
    if (op===transform && !cuts.length) issue('转换前请明确填写阈值。');
    if (op!==transform && cuts.some(v=>v<0)) issue('评分阈值不能为负数。');
    if (op!==search && cuts.length>1 && !(grid && cuts.length===d.layers.length))
      issue(grid?'请填一个共用阈值，或按图层顺序各填一个。':'此方法只接受一个固定阈值。');
  }
  return p;
}

const labels={statistics:'计算评分',range:'比较范围',sample:'生成划分',sre:'计算包络'};
const button=(id,name)=>html`<button class="utility" type="button" data-act="bm" id="bm-${id}" data-bm-act="${id}">${name}</button>`;
const select=(d,key,name,values)=>html`<label>${name}<select id="bm-${key}" data-bm="${key}">
  ${entries(values).map(([k,v])=>option(k,v,d[key]))}</select></label>`;
const input=(d,key,name,example='',col=false)=>html`<label>${name}
  <input type="text" autocomplete="off" data-bm="${key}" id="bm-${key}" list="${col?'bm-headers':''}"
    placeholder="${example}" value="${Array.isArray(d[key])?d[key].join(', '):d[key]}"></label>`;
const num=(d,key,name,min,max,step='any',optional=false)=>html`<label>${name}<input type="number" id="bm-${key}"
  data-bm="${key}" min="${min}" max="${max}" step="${step}" value="${d[key]}" ${!optional&&'required'}></label>`;
function tableInput(s,d) {
  const preview=s.bmPreview?.path===d.csv?s.bmPreview:null;
  const {tool,operation}=d;
  return html`<div class="row split"><div><b>${nameOf(d.csv) || '观测与预测数据'}</b>
    <small>一张 CSV，最多 25 万行、128 MiB。</small></div>
    <div class="row">${button('csv',d.csv?'更换 CSV':'选择 CSV')}${d.csv && !preview?.headers && button('preview','读取表头')}</div></div>
    ${d.csv && !preview?.headers && html`<small>${d.csv}</small>`}
    ${preview?.error && message(preview.error+' 可手动填写列名。','warn')}
    ${preview?.headers && html`<details class="extra"><summary>预览表格 · ${preview.headers.length} 列</summary>
      <small>${d.csv}</small>${tabular(preview.headers,preview.rows)}</details><datalist id="bm-headers">
      ${preview.headers.map(n=>html`<option value="${n}"></option>`)}</datalist>`}
    <div class="fields">
      ${tool==='range'?html`${input(d,'current','基期列','base')}
        ${input(d,'future','对照期列','later, future')}`:html`
        ${!(tool==='statistics' && operation===transform) && input(d,'observed',
          tool==='sre'?'发生标签列（可留空）':'观测列',tool==='sre'?'留空视为全部发生':'obs',true)}
        ${tool==='statistics' && input(d,'predicted','预测列','fit',true)}
        ${tool==='sre' && input(d,'columns','连续变量列','bio1, bio2')}`}
    </div>
    ${tool==='range' && html`<small>列名用逗号分隔。一个基期可对应多个对照期，或按列顺序一对一比较。</small>`}
    ${tool==='sre' && html`<small>环境列用逗号分隔。填写标签列时，只用值为 1 的行计算包络。留空会使用全部记录。</small>`}
    ${tool==='sample' && html`<small>观测列只允许 0 和 1，无缺失值。</small>`}`;
}
function rasterInput(d) {
  const pair=d.tool==='range';
  return html`<div class="row split"><b>GeoTIFF · ${d.layers.length} 张</b>${button('layers','选择图层')}</div>
    <small>${pair?'首层为基期，其余依次与首层比较。各期需同网格、EPSG:4326。':'按以下顺序对应各层阈值。各图层需使用 EPSG:4326。'}</small>
    ${d.layers.map((file,i)=>html`<div class="row split bm-layer"><div>
      <b>${pair?(i?'对照 '+i:'基期'):i+1} · ${nameOf(file)}</b><small>${file}</small></div>
      <div class="row">${[['up','上移',i===0],['down','下移',i===d.layers.length-1],['remove','移除',false]].map(([act,text,off])=>
        html`<button class="link" data-act="bm" data-bm-act="${act}" data-index="${i}" ${off&&'disabled'}
          aria-label="${text} ${nameOf(file)}">${text}</button>`)}</div>
    </div>`)}`;
}
function metricList(cfg,name,items) {
  return html`<div><h3>${name}</h3><div class="pick-grid">${items.map(key=>html`<label class="choice">
    <input type="checkbox" id="bm-metric-${key}" data-bm="metrics" data-bm-metric="${key}" value="${key}"
      ${cfg.metrics.includes(key)&&'checked'}>${key}</label>`)}</div></div>`;
}
function statistics(d) {
  const cfg=settings(d),op=cfg.operation,m=cfg.metrics;
  if (op===transform) return html`${input(cfg,'threshold',raster(d)?'全局阈值或按图层逐个填写':'截断值',raster(d)?'0.5 或 0.5, 0.7':'0.5')}
    <label class="check"><input type="checkbox" id="bm-do_filtering" data-bm="do_filtering"
      ${cfg.do_filtering&&'checked'}>过滤模式，达到阈值保留原值</label>
    <small>低于阈值记为 0。未勾选时达到阈值记为 1。缺失位置仍为空。</small>`;
  const other=html`<div class="stack">${metricList(cfg,'数值预测',numeric)}
    ${m.includes('Rsquared_aj') && num(cfg,'k','环境变量数 k',0,2147483647,1,true)}
    ${metricList(cfg,'分类预测',classes)}
    ${has(m,classes) && input(cfg,'levels','整数类别编码（可选）','按观测列识别，或填 0, 1, 2')}
    <small>分类预测要求观测与预测均为整数编码。ACCURACY 是二元指标，Accuracy 属于分类指标。</small></div>`;
  return html`${op!==abundance && html`${metricList(cfg,'二元预测',op===direct?simple:[...simple,...extra])}
    <small>观测列取 0 或 1。预测值在 0 至 1 或 0 至 1000 内，阈值使用相同尺度。</small>
    <div class="fields">${input(cfg,'threshold',op===direct?'固定阈值（可选）':'自定候选阈值（可选）',op===direct?'自动取 0.5 或 500':'例如 0.2, 0.5, 0.8')}
      ${op===search && num(cfg,'nb_thresh','自动搜索点数',1,10000,1)}
      ${m.includes('MPA') && num(cfg,'mpa_perc','MPA 发生点比例',0,1)}</div>
    ${op===search&&html`<small>候选阈值留空时自动搜索。AUC、BOYCE 和 MPA 使用各自的计算规则。</small>`}`}
    ${op===abundance?other:op===search && html`<details class="extra" ${has(m,[...numeric,...classes])&&'open'}>
      <summary>数值与分类指标</summary>${other}</details>`}`;
}

function rules(d) {
  if (d.tool==='statistics') return statistics(d);
  if (d.tool==='sample') return html`<div class="fields">${num(d,'ratio','训练比例',0,1)}
    ${num(d,'seed','随机种子',1,Number.MAX_SAFE_INTEGER,1)}</div><small>按二元标签分层，导出各行的训练和验证归属。</small>`;
  if (d.tool==='range') return html`<div class="fields">${select(d,'basis','比较依据',bases)}
    ${d.basis==='binary' && num(d,'range_cut','二元截断值（可选）',null,null,'any',true)}</div>
    <small>${d.basis==='binary'?'已有 0 / 1 可留空。使用连续预测时，达到阈值记为 1。':
      d.basis==='ordinal'?'等级为非负整数，差值为对照期减基期。':'非负数值比较升降。仅在两端都有有效值的位置统计。'}</small>`;
  return html`${num(d,'quantile','双尾各自的分位比例',0,.5)}
    <small>0 表示使用完整范围，0.025 表示两端各去掉 2.5%。始终预测原表，可额外添加同名变量的 CSV 或栅格情景。</small>
    ${entries(d.scenarios).map(([key,paths])=>html`<div class="row split"><div><b>${key}</b>
      <small>${paths.map(nameOf).join('、')}</small></div><button class="link danger" data-act="bm"
      data-bm-act="drop" data-name="${key}">移除</button></div>`)}
    <div>${button('add-scene','添加预测情景')}</div>`;
}
export function biomodForm(s) {
  const d=draft(s);
  return html`<div class="work-grid" id="bm-page"><div class="stack">
    <section class="panel stack"><h2>1　选择工具</h2>
      <div class="fields">${select(d,'tool','分析类型',tools)}
        ${d.tool==='statistics' && select(d,'operation','计算方法',operations)}</div>
      <small>分析设置和输入随工程保存。提交只使用本页数据，不改变训练工程中的观测与图层。</small>
    </section>
    <section class="panel stack"><h2>2　指定输入</h2>
      ${supportsRaster(d) && select(d,'source','数据来源',{csv:'CSV 表格',raster:'GeoTIFF 栅格'})}
      ${raster(d)?rasterInput(d):tableInput(s,d)}
    </section>
    <section class="panel stack"><h2>3　计算规则</h2>${rules(d)}</section>
    </div>
    <aside class="panel stack" id="bm-inspector"><h2>分析计划</h2>
      <div id="bm-plan" aria-live="polite"></div>
      <button id="biomod-run" class="primary" data-act="biomod">${d.tool==='statistics' && d.operation===transform?'转换预测值':labels[d.tool]}</button>
    </aside></div>`;
}
export function biomodPlan(s,busy) {
  const box=$('#bm-plan'),button=$('#biomod-run');
  if (!box || !button) return;
  const d=draft(s);
  let problem='';
  try {
    const bad=$('#bm-page :invalid');
    if (bad) issue(bad.validationMessage);
    biomodRequest(s);
  } catch(error) {problem=error.message;}
  const op=d.tool==='statistics'?d.operation:({range:'bm_RangeSize',sample:'bm_SampleBinaryVector',sre:'bm_SRE'})[d.tool];
  const n=d.tool==='statistics'?(d.operation===transform?'转换预测值':settings(d).metrics.length+' 个指标'):
    d.tool==='range'?Math.max(0,raster(d)?d.layers.length-1:d.future.length)+' 组比较':
    d.tool==='sample'?'训练与验证掩码':d.columns.length+' 项变量范围';
  paint(box,html`<div class="stack"><b>${op}</b>
    <dl class="properties"><div><dt>输入</dt><dd>${raster(d)?d.layers.length+' 张栅格':nameOf(d.csv)||'未选择'}</dd></div>
      <div><dt>输出</dt><dd>${n}</dd></div></dl>
    ${problem?message(problem,'warn'):message('输入已填写。提交后由服务器核对完整数据。','good')}</div>`);
  button.disabled=busy||!!problem;
  button.title=problem;
}

function numbers(raw,whole) {
  if (!raw) return [];
  const items=pieces(raw),values=items.map(Number);
  if (items.some(v=>!/^[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/.test(v)) ||
      !values.length || values.some(v=>!Number.isFinite(v) || whole && !Number.isSafeInteger(v))) issue(whole?'请填整数编码。':'请用逗号分隔数值。');
  if (whole && new Set(values).size!==values.length) issue('类别编码不可重复。');
  if (values.length>(whole?65536:10000)) issue('输入数量超限。');
  return values;
}
export function updateBiomod(s,el) {
  const d=draft(s),cfg=settings(d),key=el.dataset.bm;
  el.setCustomValidity('');
  try {
    if (key==='metrics') {
      cfg.metrics=el.checked?[...new Set([...cfg.metrics,el.value])]:cfg.metrics.filter(k=>k!==el.value);
    } else {
      const raw=el.value.trim();
      let value=raw;
      if (el.type==='checkbox') value=el.checked;
      else if (el.type==='number') {
        if (!el.validity.valid) return false;
        value=raw?el.valueAsNumber:null;
      } else if (key==='threshold') {
        const cuts=numbers(raw,false);
        value=cuts.length>1?cuts:cuts[0]??null;
      } else if (key==='levels') value=numbers(raw,true);
      else if (['current','future','columns'].includes(key)) value=pieces(raw);
      if (['threshold','mpa_perc','k','levels','nb_thresh','do_filtering'].includes(key)) cfg[key]=value;
      else if (Object.hasOwn(d,key)) d[key]=value;
    }
    rememberBiomod(s);
    return true;
  } catch(error) {el.setCustomValidity(error.message);return false;}
}

export async function biomodAction(s,button,accepted) {
  const d=draft(s),mode=button.bmAct,i=Number(button.index);
  const choose=(title,type,multiple=false,initial=[])=>chooseFiles({title,type,multiple,initial,limit:s.boot.upload_limit});
  if (mode==='csv'||mode==='preview') {
    const file=mode==='csv'?(await choose('选择分析表','csv',false,[d.csv]))?.[0]:d.csv;
    if (!file || s.bm!==d) return false;
    d.csv=file;
    if (mode==='csv') {
      s.bmPreview=null;
      rememberBiomod(s);
      accepted();
    }
    try {
      const preview=await api('preview?'+query({path:file}));
      if (s.bm!==d || file!==d.csv) return false;
      s.bmPreview={path:file,headers:list(preview.headers).map(n=>n.trim()),rows:list(preview.rows).slice(0,6)};
    } catch(error) {
      if (s.bm!==d || file!==d.csv) return false;
      s.bmPreview={path:file,error:error.message};
    }
    return 'preview';
  } else if (mode==='layers') {
    const files=await choose('按顺序选择输入图层','raster',true,d.layers);
    if (!files || s.bm!==d) return false;
    d.layers=files;
  } else if (mode==='add-scene') {
    const key=await ask('添加预测情景',html`<label>名称<input name="scene" maxlength="80" required autofocus></label>`,
      '选择文件',values=>{
        const name=values.get('scene').trim();
        if (!/^[\p{L}\p{N}_-]+$/u.test(name) ||
            ['__proto__','constructor','prototype','current',...Object.keys(d.scenarios)].some(k=>name.toLowerCase()===k.toLowerCase()))
          issue('请使用不重复的名称，仅含文字、数字、下划线或短横线。');
        return name;
      });
    if (!key || s.bm!==d) return false;
    const paths=await choose('情景 · '+key,'either',true);
    if (!paths || s.bm!==d) return false;
    d.scenarios[key]=paths;
  } else if (mode==='drop') delete d.scenarios[button.name];
  else if (mode==='remove') d.layers.splice(i,1);
  else if (mode==='up'||mode==='down') {
    const other=i+(mode==='up'?-1:1);
    if (d.layers[i] && d.layers[other]) [d.layers[i],d.layers[other]]=[d.layers[other],d.layers[i]];
  } else return false;
  rememberBiomod(s);
  return true;
}

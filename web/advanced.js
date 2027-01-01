// Optional Project settings are edited as patches. A cancelled dialog never edits its source.
import {solverConflict,inactiveAxis,fixedDnn} from './solvers.js';
import {html,ask,message,nameOf,entries,list,option} from './ui.js';

export const variables=p=>p.table_columns.length?p.table_columns:p.layers.map(f=>nameOf(f).replace(/\.tiff?$/i,''));
const binary=p=>['presence','binary'].includes(p.response);
const eligibleClimate=p=>!['ordinal','multiclass'].includes(p.response);
const climates=p=>entries(p.scenarios).filter(([,paths])=>paths.length && paths.every(f=>/\.tiff?$/i.test(f))).map(([k])=>k);
const check=(key,text,selected=false,value='yes')=>html`<label class="check">
  <input type="checkbox" name="${key}" value="${value}" ${selected && 'checked'}>${text}</label>`;
const field=(name,text,value='',type='text',placeholder='')=>html`<label>${text}
  <input name="${name}" type="${type}" value="${value}" step="any" placeholder="${placeholder}"></label>`;
const trigger=(task,id,text,index='',style='utility')=>html`<button type="button" class="${style}" id="${id}"
  data-act="advanced" data-task="${task}" data-index="${index}">${text}</button>`;
const optionalNumber=(data,key)=>data.get(key)?.trim()?Number(data.get(key)):null;
const listOf=(names,key,selected=[])=>html`<div class="pick-grid">${names.map(name=>check(key,name,selected.includes(name),name))}</div>`;

export function predictorTools(p) {
  const filter=list(p.env_filter);
  return html`<section class="panel stack"><h2>环境变量与样本</h2>
    <div class="row split"><h3>折内变量筛选</h3>
      <div class="row">${trigger('screen','screen-open',p.screen?'编辑筛选':'设置筛选')}
      ${p.screen && trigger('clear-screen','screen-clear','关闭','','link')}</div></div>
    ${p.screen?html`<small>${p.screen.max_correlation!=null?(p.screen.method==='spearman'?'Spearman |ρ| ≥ ':'Pearson |r| ≥ ')+p.screen.max_correlation+'　':''}
      ${p.screen.max_vif!=null?'VIF > '+p.screen.max_vif+'　':''}
      ${list(p.screen.protect).length?'保护 '+p.screen.protect.join('、'):''}</small>`:
      html`<small>未启用。可在各折训练样本内筛选高度相关或方差膨胀较大的预测变量。</small>`}
    ${(binary(p)||filter.length>0) && html`<div class="row split"><h3>环境空间稀疏化</h3><div class="row">
      ${trigger('filter','env-filter-open',filter.length?'编辑分箱':'选择变量')}
      ${filter.length>0 && trigger('clear-filter','env-filter-clear','关闭','','link')}</div></div>
    <small>${filter.length?filter.map(v=>v.variable+(v.bins?'（'+v.bins+' 箱）':'（宽度 '+v.width+'，原点 '+v.origin+'）')).join('、')+(p.env_keep==='seeded'?' · 代表点种子 '+(p.env_seed??p.seed):' · 保留首条'):
      '未启用。仅对发生点按环境值等宽分箱，每个组合保留原始顺序中的第一条。'}</small>`}</section>`;
}

async function screening(p) {
  const names=variables(p);
  if (!names.length) throw new Error('请先在工程数据中选择预测变量。');
  const spec=p.screen || {max_correlation:0.85,max_vif:5,protect:[]};
  const missing=list(spec.protect).filter(name=>!names.includes(name));
  return ask('折内变量筛选',html`
    <p>各训练折独立筛选。留空可关闭其中一项，至少保留一项判据。</p>
    <label>相关方法<select name="method" id="screen-method">
      ${option('pearson','Pearson 线性相关',spec.method||'pearson')}
      ${option('spearman','Spearman 秩相关',spec.method)}</select></label>
    <small>方法只用于相关筛选。VIF 仍按原始变量计算。</small>
    <div class="fields">${field('max_correlation','绝对相关系数 ≥',spec.max_correlation,'number')}
      ${field('max_vif','方差膨胀因子（VIF）>',spec.max_vif,'number')}</div>
    <h3>保护变量</h3>${listOf(names,'protect',list(spec.protect))}
    ${missing.length>0&&message('下列变量已不在输入中，应用后会从保护名单移除。'+missing.join('、'),'warn')}
    <small>分类变量保留。请按研究假设选择需要保护的连续变量，实际筛选结果见各折输出。</small>`,
    '应用筛选',data=>{
      const max_correlation=optionalNumber(data,'max_correlation'),max_vif=optionalNumber(data,'max_vif');
      if (max_correlation==null && max_vif==null) throw new Error('请至少填写一种筛选阈值。');
      if (max_correlation!=null && !(max_correlation>0 && max_correlation<=1)) throw new Error('相关系数阈值须大于 0，且不超过 1。');
      if (max_vif!=null && !(max_vif>=1)) throw new Error('VIF 阈值应至少为 1。');
      return {screen:{method:data.get('method'),max_correlation,max_vif,protect:data.getAll('protect')}};
    });
}

async function thinning(p) {
  if (!binary(p)) throw new Error('环境分箱仅用于出现点或实测有无响应。');
  const names=variables(p).filter(name=>!list(p.categorical).includes(name));
  if (!names.length) throw new Error('请先选择连续的环境预测变量。');
  const old=list(p.env_filter), missing=old.filter(v=>!names.includes(v.variable));
  return ask('环境空间稀疏化',html`
    <p>按多个变量联合分箱，仅从每个组合保留一个发生点。实测缺失和背景点不参与抽稀。</p>
    <label>代表记录<select id="env-keep" name="env_keep">${option('first','保留原表首条',p.env_keep||'first')}
      ${option('seeded','按工程随机种子选取 · '+p.seed,p.env_keep)}</select></label>
    <label id="bin-seed-label">独立分箱种子（可选）<input type="number" name="env_seed" min="1" step="1"
      max="9007199254740991" placeholder="留空使用工程种子" value="${p.env_seed}"></label>
    <small>${p.table_columns.length?'按箱数时须填写每个变量的下界和上界，发生点越界会报错。':'按箱数时以掩膜内环境变量共同有效区的范围为准。'}按宽度时沿用物理单位。</small>
    ${missing.length>0 && message('输入中已无 '+missing.map(v=>v.variable).join('、')+'，应用后将移除相应设置。','warn')}
    ${names.map((name,i)=>{
      const spec=old.find(v=>v.variable===name);
      return html`<div class="bin-axis"><div class="fields">
        ${check('variable',name,!!spec,name)}
        <label>分箱方式<select name="mode-${i}" data-bin-mode>
          ${option('width','固定宽度',spec?.bins?'bins':'width')}${option('bins','指定箱数',spec?.bins?'bins':'width')}
        </select></label></div>
        <div class="fields" data-width>${field('width-'+i,'宽度',spec?.width??1,'number')}${field('origin-'+i,'原点',spec?.origin??0,'number')}</div>
        <div class="fields" data-count>${field('bins-'+i,'箱数（1–10000）',spec?.bins??10,'number')}
          ${p.table_columns.length>0 && field('min-'+i,'下界',spec?.range?.[0],'number')}
          ${p.table_columns.length>0 && field('max-'+i,'上界',spec?.range?.[1],'number')}</div>
        </div>`;
    })}`,'应用分箱',data=>{
      const env_filter=data.getAll('variable').map(variable=>{
        const i=names.indexOf(variable);
        if (data.get('mode-'+i)==='bins') {
          const bins=optionalNumber(data,'bins-'+i);
          if (!Number.isInteger(bins)||bins<1||bins>10000) throw new Error(variable+' 箱数须为 1 至 10000 的整数。');
          if (!p.table_columns.length) return {variable,bins};
          const range=[optionalNumber(data,'min-'+i),optionalNumber(data,'max-'+i)];
          if (!range.every(Number.isFinite)||range[0]>=range[1]) throw new Error(variable+' 的上下界必须完整且下界小于上界。');
          return {variable,bins,range};
        }
        const width=optionalNumber(data,'width-'+i), origin=optionalNumber(data,'origin-'+i);
        if (!(width>0) || !Number.isFinite(origin)) throw new Error(variable+' 需要正的分箱宽度和有效原点。');
        return {variable,width,origin};
      });
      if (!env_filter.length) throw new Error('请至少勾选一个变量，或取消后在外层关闭分箱。');
      const env_keep=data.get('env_keep'),seed=optionalNumber(data,'env_seed');
      return {env_filter,env_keep,env_seed:env_keep==='seeded' && seed!=null?seed:undefined};
    },true,d=>{
      const keep=d.querySelector('#env-keep'),seed=d.querySelector('[name=env_seed]');
      keep.onchange=()=>{seed.disabled=keep.value!=='seeded';seed.parentElement.hidden=seed.disabled;};
      keep.onchange();
      d.querySelectorAll('[data-bin-mode]').forEach(select=>{
        const row=select.closest('.bin-axis');
        select.onchange=()=>{
          row.querySelector('[data-width]').hidden=select.value!=='width';
          row.querySelector('[data-count]').hidden=select.value!=='bins';
        };
        select.onchange();
      });
    });
}

const criteria={or10:'10% 分位遗漏率 · OR10 ↓',or_mtp:'最低训练阈值遗漏率 · OR MTP ↓',
  auc:'验证 AUC ↑',ncoef:'非零系数数目 ↓',aicc:'小样本校正 AICc ↓'};
export function selectionTools(p) {
  if (!p.models.includes('MAXNET')) return '';
  if (!p.tune) return p.search.MAXNET?.selection?message('已暂停 MAXNET 候选优选。再次开启调参后可以继续使用。'):'';
  const spec=p.search.MAXNET?.selection;
  return html`<div class="row split"><h3>MAXNET 候选优选</h3><div class="row">
    ${trigger('selection','maxnet-selection',spec?'编辑排序':'设置排序')}
    ${spec&&trigger('clear-selection','maxnet-selection-clear','关闭','','link')}</div></div>
    <small>${spec?'优先顺序 · '+spec.order.join(' → '):'未启用。可按遗漏率、验证 AUC 和模型复杂度逐级优选。'}</small>`;
}
async function selection(p) {
  if (!p.models.includes('MAXNET') || !p.tune) throw new Error('请先选择 MAXNET 并开启调参。');
  if (p.grid?.MAXNET) throw new Error('MAXNET 已有单参数网格，请先核对原配置。');
  const prior=p.search?.MAXNET, old=prior?.selection;
  const order=old?.order || ['or10','auc','ncoef'];
  const out=await ask('MAXNET 候选优选',html`
    ${!prior && message('尚未配置联合网格。确认后将使用特征 L、LQ × 正则乘数 1、2，内层三折，每次外层拟合比较 4 组候选。')}
    <small>从第一项起依次比较，跳过空项。↓ 优先较小值，↑ 优先较大值。此规则仅用于 MAXNET 联合网格。</small>
    <div class="fields">${[0,1,2,3,4].map(i=>html`<label>第 ${i+1} 优先
      <select name="criterion-${i}">${option('','不使用',order[i])}
        ${entries(criteria).map(([key,name])=>option(key,name,order[i]))}</select></label>`)}
      ${field('max_or10','OR10 上限（留空不限制）',old?old.max_or10:0.15,'number')}</div>
    ${check('domain','用于 AICc 的训练背景等权，且能代表本研究的背景域',old?.aicc_domain==='training_background')}
    <small>只有在确认上述条件后才能使用 AICc。不得把偏倚采样背景或实测缺失直接视作代表性背景域。</small>
    ${check('converged','只选择满足收敛判据的候选',old?.require_convergence)}
    ${check('retain','保留候选输入、预测和系数供审计',old?.retain_candidates)}
    <small>完整审计文件可能包含样本信息，并增加磁盘占用。</small>`,
    '应用排序',data=>{
      const order=Array.from({length:5},(_,i)=>data.get('criterion-'+i)).filter(Boolean);
      if (!order.length || new Set(order).size!==order.length) throw new Error('请至少选择一项且不要重复。');
      if (order.includes('aicc')&&!data.has('domain')) throw new Error('使用 AICc 前须确认训练背景等权且具有代表性。');
      checkSelection(p,order.includes('aicc'));
      const max_or10=optionalNumber(data,'max_or10');
      if (max_or10!=null && !(max_or10>=0 && max_or10<=1)) throw new Error('OR10 上限须在 0 至 1 之间。');
      return {order,max_or10,require_convergence:data.has('converged'),retain_candidates:data.has('retain'),
        ...(order.includes('aicc')?{aicc_domain:'training_background'}:{})};
    },true);
  if (!out) return null;
  const base=prior || {axes:{maxnet_features:['L','LQ'],maxnet_penalty:[1,2]},budget:4,folds:3};
  return {search:{...p.search,MAXNET:{...base,selection:out}}};
}

export function densityOptions(source) {
  if (!source) return source;
  const {lpd_boundary='inclusive',...rest}=source;
  return rest.density ? {...rest,lpd_boundary} : rest;
}

export function aoaTools(p) {
  const spec=p.aoa_options;
  if (!p.aoa) return html`<small>按分折估计环境支持度，可选样本密度和分类变量编码。</small>`;
  return html`<div class="row split"><small>${spec?.pair_sample?'抽样 '+spec.pair_sample+' 对':'精确距离'}
    ${spec?.density?(spec.lpd_boundary==='strict'?' · LPD 严格小于':' · LPD 包含边界'):''}${spec?.encode_factors?' · 分类编码':''}</small>
    ${trigger('aoa','aoa-options','AOA 参数')}</div>`;
}
function aoaOptions(p) {
  const spec=p.aoa_options || {};
  return ask('模型适用范围（AOA）',html`
    ${check('density','输出局部样本密度（LPD）',spec.density)}
    <label id="lpd-control" hidden>LPD 半径边界
      <select id="lpd-boundary" name="lpd_boundary" disabled>
        ${option('inclusive','包含边界 · 距离 ≤ 半径（默认）',spec.lpd_boundary??'inclusive')}
        ${option('strict','严格小于 · 距离 < 半径（CAST 参考）',spec.lpd_boundary??'inclusive')}
      </select>
      <small>半径为 0 时，包含边界会计入零距离记录，严格小于时计数为 0。此选项不改变 AOA 的判定。</small>
    </label>
    ${check('encode_factors','对分类变量进行独热编码',spec.encode_factors)}
    <small>编码后最多 24 列。LPD 统计标准化环境空间内落在指定半径中的训练记录数。</small>
    ${field('pair_sample','用于标准化的样本对数',spec.pair_sample??0,'number')}
    <small>0 使用精确计算，最多 10,000 行。抽样请输入 10,000 至 2,000,000 的整数，最多支持 200,000 行。仅标准化使用的平均距离采用抽样估计，其余距离计算保持精确。</small>`,
    '应用参数',data=>{
      const pair_sample=optionalNumber(data,'pair_sample');
      if (!Number.isInteger(pair_sample) || pair_sample!==0 && (pair_sample<10000 || pair_sample>2000000)) throw new Error('请填 0 或 10,000 至 2,000,000 的整数。');
      const density=data.has('density'),encode_factors=data.has('encode_factors');
      return {aoa_options:density||pair_sample||encode_factors?
        densityOptions({density,encode_factors,pair_sample,lpd_boundary:data.get('lpd_boundary')??'inclusive'}):undefined};
    },false,d=>{
      const density=d.querySelector('[name=density]'), boundary=d.querySelector('#lpd-boundary');
      const sync=()=>{
        d.querySelector('#lpd-control').hidden=!density.checked;
        boundary.disabled=!density.checked;
      };
      density.onchange=sync;
      sync();
    });
}

function problem(group,p) {
  if (!eligibleClimate(p)) return '分类响应不适用。';
  if (group.models.some(x=>!p.models.includes(x))) return '部分模型已不在当前选择中，请调整。';
  const keys=climates(p);
  if (Object.values(group.scenarios).some(k=>!keys.includes(k))) return '部分栅格情景缺失，请调整。';
  return '';
}
export function climateTools(s) {
  const p=s.project,groups=list(p.climate_groups);
  if (s.source || s.validateOnly) return groups.length?message('气候不确定性比较保留在草稿中，仅在新训练时计算。'):'';
  if (!eligibleClimate(p) && !groups.length) return '';
  return html`<section class="panel stack"><h2>多气候模式不确定性</h2>
    <small>在同一时段和路径内选择至少两个气候模式及两个单模型。只比较网格一致的二元或连续预测。</small>
    ${groups.map((group,i)=>html`<div class="scene">
      <div class="row split"><b>${group.name} · ${group.period} · ${group.pathway}</b><div class="row">
        ${trigger('climate','climate-edit-'+i,'编辑',i,'link')}${trigger('remove-climate','climate-remove-'+i,'移除',i,'link danger')}
      </div></div><small>${entries(group.scenarios).map(([k,v])=>k+' → '+v).join('、')} · ${group.models.join('、')}</small>
      ${problem(group,p)&&message(problem(group,p),'warn')}</div>`)}
    <div>${trigger('climate','climate-add','添加比较组')}</div></section>`;
}

async function editClimate(p,index) {
  if (!eligibleClimate(p)) throw new Error('多气候模式比较仅适用于二元或连续响应。');
  const groups=list(p.climate_groups),old=groups[index]||{};
  if (index<0 && groups.length>=8) throw new Error('最多可建立 8 个气候比较组。');
  const scenes=climates(p);
  if (scenes.length<2 || p.models.length<2) throw new Error('请先添加至少两个其他栅格情景，并选择至少两个单模型。');
  const spec=await ask('配置气候模式比较组',html`
    <div class="fields">${field('name','组名',old.name,'text','例如 中期比较')}
      ${field('period','共同时间段',old.period,'text','例如 2041-2060')}
      ${field('pathway','共同路径',old.pathway,'text','例如 SSP245')}</div>
    <h3>栅格情景与气候模式（GCM）</h3>
    <small>每个勾选的情景需填写一个唯一的气候模式名。时间段、路径和模型输入请按原始数据核对。</small>
    ${scenes.map((name,i)=>{
      const found=entries(old.scenarios).find(([,scenario])=>scenario===name);
      return html`<div class="fields scene-choice">${check('scenario',name,!!found,name)}
        ${field('gcm-'+i,'GCM 名称',found?.[0])}</div>`;
    })}
    <h3>单模型（SDM）</h3>${listOf(p.models,'model',old.models||p.models)}`,
    '保存到草稿',data=>{
      const name=data.get('name').trim(),period=data.get('period').trim(),pathway=data.get('pathway').trim();
      if (!name||!period||!pathway) throw new Error('请填写组名、共同时间段和路径。');
      if (groups.some((v,i)=>i!==index && v.name.toLowerCase()===name.toLowerCase())) throw new Error('比较组名称重复。');
      const label=v=>v && new TextEncoder().encode(v).length<=128 && !/^[=+@-]/.test(v);
      if (!label(name)||!label(period)||!label(pathway)||name.includes('/')||name.includes('\\')||['.','..'].includes(name)) {
        throw new Error('名称与共同标签须为有效文本，最长 128 字节。组名不含路径分隔符。');
      }
      const pairs=data.getAll('scenario').map(s=>[data.get('gcm-'+scenes.indexOf(s)).trim(),s]);
      const models=data.getAll('model');
      if (models.length<2 || pairs.length<2) throw new Error('请至少选择两个情景和两个模型。');
      if (pairs.length>16 || models.length>14 || pairs.length*models.length>64) throw new Error('每组最多 16 个气候模式、14 个单模型及 64 个交叉组合。');
      if (pairs.some(([k])=>!label(k)) || new Set(pairs.map(([k])=>k.toLowerCase())).size!==pairs.length) {
        throw new Error('每个选中情景都需要不同的 GCM 名称。');
      }
      return {name,period,pathway,scenarios:Object.fromEntries(pairs),models};
    },true);
  if (!spec) return null;
  const next=groups.slice();
  if (index<0) next.push(spec); else next[index]=spec;
  return {climate_groups:next};
}

export async function advanced(task,p,index) {
  switch (task) {
    case 'screen': return screening(p);
    case 'filter': return thinning(p);
    case 'selection': return selection(p);
    case 'aoa':return aoaOptions(p);
    case 'climate':return editClimate(p,index);
    case 'clear-screen':return {screen:undefined};
    case 'clear-filter':return {env_filter:[],env_keep:undefined,env_seed:undefined};
    case 'clear-selection':return {search:{...p.search,MAXNET:{...p.search.MAXNET,selection:undefined}}};
    case 'remove-climate':return {climate_groups:p.climate_groups.filter((_,i)=>i!==index)};
  }
}

export function checkAdvanced(p,kind) {
  const issue=solverConflict(p);
  if (issue) throw new Error(issue);
  const fields=variables(p);
  if (kind==='train') {
    for (const key of ['diagnostic_models','importance_variables','curve_variables']) {
      const allowed=key==='diagnostic_models'?p.models:fields;
      const invalid=list(p[key]).find((v,i)=>!allowed.includes(v)||p[key].indexOf(v)!==i);
      if (invalid!=null) throw new Error('单模型诊断中有重复或不存在的项目，请核对 '+invalid+'。');
    }
    if (p.bivariate && list(p.curve_variables).length===1) throw new Error('双变量响应曲线至少需要两个变量。请调整诊断范围。');
  }
  const missing=[...list(p.screen?.protect),...list(p.env_filter).map(v=>v.variable)].filter(k=>!fields.includes(k));
  if (missing.length) throw new Error('下列变量已不在当前输入，请核对筛选和分箱设置。'+missing.join('、'));
  if (list(p.env_filter).length && (!binary(p) || p.env_filter.some(v=>list(p.categorical).includes(v.variable)))) {
    throw new Error('环境稀疏化只使用二元响应中的连续变量，请重新核对分箱。');
  }
  if (p.bias_layer && (p.response!=='presence' || !p.layers.length || p.pseudo_absence!=='random' ||
      p.reference_sampling || p.aggregation!==1 || list(p.priority_masks).length || list(p.factor_priority).length ||
      p.table_columns.length || p.layers.includes(p.bias_layer) || Object.values(p.scenarios).flat().includes(p.bias_layer))) throw new Error('调查强度层需为独立栅格，限随机背景。请关闭参考采样、聚合和优先掩膜。');
  if (p.tune && p.search.MAXNET?.selection && kind!=='prepare') checkSelection(p,!!p.search.MAXNET.selection.aicc_domain);
  if (p.cv_buffer_km>0 && ['group','grid','kfold','user'].includes(p.cv) && p.aoa) {
    throw new Error('逐折缓冲暂不支持 AOA。请关闭 AOA 或调整验证方案。');
  }
  if (kind==='train' && p.aoa && list(p.categorical).length && !p.aoa_options?.encode_factors) {
    throw new Error('当前工程含分类变量，请在 AOA 参数中启用独热编码或关闭 AOA。');
  }
  if (kind==='train' && list(p.climate_groups).length) {
    if (entries(p.prediction_stacks).length) throw new Error('气候不确定性比较限环境栅格，不能与成员预测栈同时使用。');
    if (p.pa_repetitions!==1 || p.cv_repetitions!==1 || p.cv==='strat_both' || (p.cv==='env_all' && fields.length>1)) {
      throw new Error('气候不确定性比较限单次训练。请检查背景重复和验证重复设置。');
    }
    const issue=list(p.climate_groups).map(g=>problem(g,p)).find(Boolean);
    if (issue) throw new Error('请核对气候比较组。'+issue);
  }
}

export function normalizeAdvanced(p) {
  const bad=message=>{throw new Error(message);};
  p.env_filter??=[];
  if (Array.isArray(p.env_filter)) p.env_filter=p.env_filter.map(v=>{
    if (v?.bins==null) return {origin:0,...v};
    const axis={...v};
    if (axis.origin===0) delete axis.origin;
    return axis;
  });
  if (!p.env_filter.length) delete p.env_keep; else p.env_keep??='first';
  if (p.env_keep!=='seeded') delete p.env_seed;
  p.climate_groups??=[];
  if (!Array.isArray(p.env_filter)||p.env_filter.some(v=>!v||typeof v.variable!=='string'||
      (v.bins!=null ? !Number.isInteger(v.bins)||v.bins<1||v.bins>10000||v.width!=null||v.origin!=null||
        (p.table_columns.length>0&&(!Array.isArray(v.range)||v.range.length!==2||!v.range.every(Number.isFinite)||v.range[0]>=v.range[1])) :
        !(v.width>0)||!Number.isFinite(v.origin)))) {
    bad('请核对环境稀疏化变量名、分箱宽度或箱数与范围。');
  }
  if (!Array.isArray(p.climate_groups)||p.climate_groups.some(g=>!g||typeof g.name!=='string'||!Array.isArray(g.models)
    ||!g.scenarios||Array.isArray(g.scenarios)||typeof g.scenarios!=='object')) bad('请核对气候模式比较组格式。');
  if (p.screen!=null && (typeof p.screen!=='object' || Array.isArray(p.screen) ||
    (p.screen.protect!=null && !Array.isArray(p.screen.protect)))) {
    bad('变量筛选需要相关系数、VIF 阈值及保护变量列表。');
  }
  if (p.screen) {
    p.screen.method??='pearson';
    if (!['pearson','spearman'].includes(p.screen.method)) bad('相关筛选只支持 Pearson 或 Spearman。');
  }
  if (p.aoa && p.aoa_options!=null && (typeof p.aoa_options!=='object'||Array.isArray(p.aoa_options))) {
    bad('AOA 参数需要包含距离抽样、分类编码或密度选项的对象。');
  }
  const selection=p.search.MAXNET?.selection;
  if (selection && (!Array.isArray(selection.order)||!selection.order.length||
    selection.order.some(k=>!Object.hasOwn(criteria,k))||new Set(selection.order).size!==selection.order.length)) bad('请核对 MAXNET 优选依据与顺序。');
  if (selection?.order.includes('aicc') && selection.aicc_domain!=='training_background') bad('AICc 必须显式声明训练背景域。');
  if (!p.aoa) delete p.aoa_options;
  else if (p.aoa_options) {
    p.aoa_options=densityOptions(p.aoa_options);
    if (p.aoa_options.density && !['inclusive','strict'].includes(p.aoa_options.lpd_boundary)) {
      bad('LPD 半径边界只接受 inclusive 或 strict。');
    }
  }
}

function checkSelection(p,aicc) {
  if (p.tuning_metric && p.tuning_metric!=='AUCroc') throw new Error('候选优选需要将调参指标设为自动或 AUCroc。');
  if (aicc && (p.response!=='presence' || !['random','user'].includes(p.pseudo_absence) || p.weights==='user' ||
      p.scale_models || p.bias_layer || list(p.priority_masks).length || list(p.factor_priority).length)) {
    throw new Error('AICc 只适用于明确声明的等权代表性训练背景。请核对定向抽样、调查强度、用户权重、实测缺失和预测校准。');
  }
}

export function runOptions(p,kind) {
  const out={...p};
  delete out.biomod;
  delete out.enmeval;
  const projects=['train','project','assemble'].includes(kind);
  if (!projects || (!binary(p) && p.response!=='relative')) delete out.projection_on_0_1000;
  if (!projects || !['count','abundance'].includes(p.response)) delete out.projection_digits;
  if (kind!=='project' || !entries(p.prediction_stacks).length) delete out.ensemble_na_rm;
  if (kind!=='train') delete out.climate_groups;
  if (!p.aoa || kind==='project' || kind==='assemble') delete out.aoa_options;
  else if (p.aoa_options) out.aoa_options=densityOptions(p.aoa_options);
  // Keep disabled grid settings in the draft; omit incompatible settings from execution only.
  if (!p.tune) {
    out.search={...p.search};
    if (p.parameters.glm_tuning) {
      delete out.search.GLM;
      out.grid={...p.grid};
      delete out.grid.GLM;
    }
    for (const [name,spec] of entries(out.search)) {
      if (Object.keys(spec.axes).some(key=>inactiveAxis(p,name,key))) delete out.search[name];
      else if (spec.selection) out.search[name]={...spec,selection:undefined};
    }
    if (fixedDnn(p) && p.grid.DNN) {out.grid={...out.grid};delete out.grid.DNN;}
  }
  return out;
}

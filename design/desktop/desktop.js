'use strict';
const $ = id => document.getElementById(id);
const all = q => Array.from(document.querySelectorAll(q));
const pages = ['data','sample','model','scenario','result'];
const nextLabels = ['采样核查','模型设置','情景投影','预览运行','载入结果'];
const titles = {GLM:'广义线性模型',SRE:'表面范围包络',CTA:'分类与回归树',RF:'随机森林',RFd:'平衡随机森林',GBM:'梯度提升',XGBOOST:'二阶梯度提升',GAM:'广义加性模型',MARS:'多元自适应样条',FDA:'柔性判别分析',ANN:'神经网络',DNN:'深度神经网络',MAXNET:'原生最大熵',MAXENT:'独立最大熵组件'};
const responseTypes = {presence:'出现点与背景',binary:'实测有无',count:'计数',relative:'相对丰度',abundance:'丰度',multiclass:'多分类',ordinal:'有序分类'};
const strategies = {kfold:'随机 K 折',random:'随机留出',block:'空间四分块',strat_x:'经度分层',strat_y:'纬度分层',user:'CSV 折表',calibration:'训练掩码矩阵',strat_both:'经纬双向分层',env_all:'逐变量环境分层','env:1':'第一变量分层',biomod_kfold:'参考 K 折',biomod_random:'参考随机留出',biomod_sample:'二元向量抽样'};
const recipes = {inherit:'跟随全局设置',cito_default:'cito 默认 · SGD 0.01',cito_lower:'cito 低学习率 · SGD 0.001',selu_sgd:'SELU + SGD · 手动',selu_adam:'SELU + Adam · 手动',tanh_sgd:'tanh + SGD · 手动'};
const estimators = {EMmean:'算术平均',EMmedian:'中位数',EMwmean:'加权平均',EMca:'投票比例',EMmode:'众数',EMfreq:'众数频率'};
let page = 'data', currentPicker = '', obs = null, layers = [], scenarios = new Map(), extras = {}, configFile = '', draft = {}, dirty = false;
const wide = matchMedia('(min-width:1160px)');
const response = () => $('response').value;
const category = () => ['ordinal','multiclass'].includes(response());
const binary = () => ['presence','binary'].includes(response());
const mode = () => document.querySelector('[name=mode]:checked').value;
const preset = () => document.querySelector('[name=preset]:checked').value;
const models = () => all('#algorithms input:checked').map(i => i.value);
const nameOf = file => String(file || '').split(/[\\/]/).pop();
function element(name, text='', cls='') {
  const n=document.createElement(name); n.textContent=text; if(cls)n.className=cls; return n;
}
function button(text, fn, cls='') {
  const b=element('button',text,cls); b.addEventListener('click',fn); return b;
}
function choices(id, options, initial) {
  $(id).replaceChildren(...Object.entries(options).map(([value,title])=>new Option(title,value)));
  if(Object.hasOwn(options,initial)) $(id).value=initial;
}
function row(label,detail,action) {
  const item=element('div','','row'), span=element('span'); span.append(element('b',label),element('small',detail)); item.append(span); if(action)item.append(action);return item;
}
function table(node,headers,records) {
  const scroll=element('div','','scroll'), t=element('table'), top=t.createTHead().insertRow(), body=t.createTBody();
  for(const col of headers){const th=element('th',col);th.scope='col';top.append(th);}
  for(const cells of records){const tr=body.insertRow();for(const v of cells)tr.insertCell().textContent=v;}
  scroll.tabIndex=0; scroll.append(t);node.append(scroll);
}
function status(text,tone=''){$('status').textContent=text;$('status').dataset.tone=tone;}
function modal(title,body,buttons=[]) {
  $('sheetTitle').textContent=title;
  $('body').replaceChildren(...(Array.isArray(body)?body:[body]).map(v=>typeof v==='string'?element('p',v):v));
  $('actions').replaceChildren(...buttons.map(([caption,fn,cls])=>button(caption,fn,cls)));
  if(!$('sheet').open)$('sheet').showModal();else $('close').focus();
}
function close(){ $('sheet').close(); }
function failure(detail) {
  status('未完成 · 请检查输入','warn');
  modal('无法继续', [detail,'已有设置仍保留。'],[['返回检查',close,'primary']]);
}
function inspector(open) {
  $('desk').classList.toggle('closed',!open);$('toggle').setAttribute('aria-expanded',String(open));
  if(!wide.matches) {
    $('content').inert=open;
    if(open)$('closeInspector').focus();
  }else $('content').inert=false;
}
function go(target) {
  if(!$('sheet').open && !wide.matches)inspector(false);
  page=target;
  pages.forEach(k=>$(k).hidden=k!==target);
  for(const b of all('[data-go]'))if(b.dataset.go===target)b.setAttribute('aria-current','page');else b.removeAttribute('aria-current');
  $('next').querySelector('span').textContent=nextLabels[pages.indexOf(page)];
  $('content').scrollTop=0;$('content').focus({preventScroll:true});
  document.querySelector('[aria-current=page]').scrollIntoView({block:'nearest',inline:'nearest'});
  update();
}
function available() {
  if(binary())return Object.keys(titles);
  if(category())return ['CTA','RF','XGBOOST','MARS','FDA','DNN',...(response()==='ordinal'?['GLM','GAM']:[])];
  return ['GLM','CTA','RF','GBM','XGBOOST','GAM','MARS','DNN'];
}
function modelOptions(selected) {
  const valid=available();
  const wanted=selected || (binary()?['GLM','SRE']:category()?['CTA']:['GLM']);
  $('algorithms').replaceChildren(...valid.map(id=>{
    const lab=element('label','','model'), box=element('input'), span=element('span');
    box.type='checkbox';box.value=id;box.checked=wanted.includes(id);
    span.append(element('b',id),element('small',titles[id]));lab.append(box,span);return lab;
  }));
  choices('ensemble', Object.fromEntries(Object.entries(estimators).filter(([key])=> category()?['EMmode','EMfreq'].includes(key):!['EMmode','EMfreq'].includes(key)&&(binary()||key!=='EMca'))));
  $('cv').querySelector('[value=biomod_sample]').disabled=!binary();
  if(!binary()&&$('cv').value==='biomod_sample')$('cv').value='kfold';
}
function checks(){
  const fields=obs?.headers||[];
  const env=fields.filter(k=>k.startsWith('var_'));
  const required=['species'];
  if(mode()==='raster'||response()==='presence'||['block','strat_x','strat_y','strat_both'].includes($('cv').value))required.push('longitude','latitude');
  if(response()==='binary')required.push('presence');
  else if(response()!=='presence')required.push('response');
  if($('cv').value==='user')required.push('fold');
  const missing=required.filter(k=>!fields.includes(k));
  let detail=obs?.rows?missing.length?'缺少 '+missing.join('、'):obs.rows.length+' 条记录 · 字段齐全':'请选择本地 CSV 以读取内容';
  let readable=Boolean(obs?.rows?.length)&&missing.length===0;
  if(readable){
    const species=new Set(obs.rows.map(rec=>rec[fields.indexOf('species')].trim()));
    if(species.size!==1 || species.has('')){readable=false;detail='物种列必须只有一个非空名称';}
    else {
      const bad=obs.rows.findIndex(rec=>required.some(k=>{
        const value=rec[fields.indexOf(k)].trim();
        if(k==='species')return false;
        const v=Number(value);if(value===''||!Number.isFinite(v))return true;
        if(k==='longitude')return v< -180||v>=360;
        if(k==='latitude')return Math.abs(v)>90;
        if(k==='presence')return v!==0&&v!==1;
        if(k==='fold')return !Number.isInteger(v)||v<1;
        return v<0 || (response()==='relative'&&v>1) || ((category()||response()==='count')&&!Number.isInteger(v));
      }));
      if(bad>=0){readable=false;detail='第 '+(bad+1)+' 条记录含空值或超出范围的字段';}
    }
  }
  const layersOk=mode()==='table'?env.length>0&&env.length<=24:layers.length>0&&layers.length<=24;
  const invalid=all('section input[type=number]').filter(i=>!i.closest('[hidden]')&&(!i.value||!i.checkValidity()));
  return [[readable,'观测字段',detail,'data'],[layersOk,'环境变量',mode()==='table'?env.length+' 个 var_ 列':layers.length+' 个文件名 · 仍需核查栅格','data'],[!invalid.length,'采样参数',invalid.length?'请检查数值范围':strategies[$('cv').value]+' · 尚未实际分折','sample'],[models().length>0,'算法选择',models().join('、')||'至少选择一个模型','model']];
}
function update() {
  const selected=models(), fields=(obs?.headers||[]).filter(k=>k.startsWith('var_')), source=mode(), cv=$('cv').value, pres=response()==='presence';
  $('projectTitle').textContent=configFile||'未命名工程';
  $('projectStatus').textContent=dirty?'配置已修改 · 仅保存在内存':obs?obs.name:'尚未载入数据';
  $('obsName').textContent=obs?.name||'添加物种记录';
  $('obsHint').textContent=obs?.rows?obs.rows.length+' 条记录 · '+obs.headers.length+' 列':obs?'工程文件中的引用，需重新选择本地文件':'拖入 UTF-8 编码的 CSV 文件';
  $('chooseLabel').textContent=obs?'更换记录表':'选择记录表';
  $('layersTitle').textContent=source==='raster'?'环境图层':'表格变量';
  $('rasterBlock').hidden=source!=='raster';$('tableBlock').hidden=source!=='table';
  $('layersHint').textContent=layers.length?layers.length+' 张 · 尚未核查网格':'选择 1 至 24 张单波段 GeoTIFF';
  $('layerList').replaceChildren(...layers.map(name=>row(name,'环境变量',button('移除',()=>{layers=layers.filter(n=>n!==name);scenarios.clear();dirty=true;update();status('图层已变更，已清空对应情景');}))));
  $('columnHint').textContent=fields.join('、')||'未找到 var_ 环境变量列';
  $('evalHint').textContent=extras.evaluation||'可选 · 与训练数据分开';
  $('templateHint').textContent=extras.template||'可选 · EPSG:4326';
  $('maskHint').textContent=extras.mask||'可选 · 正值区域参与分析';
  $('scenarioList').replaceChildren(...Array.from(scenarios,([key,list])=>row(key,list.join('、'),button('移除',()=>{scenarios.delete(key);dirty=true;update();}))));
  $('paBlock').hidden=$('paTitle').hidden=!pres;
  $('background').parentElement.hidden=$('pa').value==='user';
  $('foldRow').hidden=!['kfold','strat_x','strat_y','strat_both','env_all','env:1','biomod_kfold'].includes(cv);
  $('fractionRow').hidden=!['random','biomod_random','biomod_sample'].includes(cv);
  $('count').textContent='已选 '+selected.length+' / '+available().length;
  $('dnnRow').hidden=!selected.includes('DNN');
  $('dnnHint').textContent=$('dnn').value.startsWith('cito_')?'固定 50、50 两个隐层，跳过 DNN 宽度搜索':$('tune').checked?'可在训练集内调参':'使用所选训练配置';
  const summary=element('dl');
  for(const [key,value] of [['响应类型',responseTypes[response()]],['样本数',obs?.rows?.length??'待导入'],['环境变量',source==='raster'?layers.length:fields.length],['参数来源',preset()==='manual'?'手动':'参考'],['基础模型',selected.join('、')||'未选择'],['并行上限',$('workers').value+' 项'],['情景数',scenarios.size]]){
    summary.append(element('dt',key),element('dd',value));
  }
  $('summary').replaceChildren(summary);
  const items=checks();
  $('readiness').replaceChildren(...items.map(([ok,title])=>element('div',(ok?'已设置 · ':'待检查 · ')+title,'ready'+(ok?' ok':''))));
  $('issues').replaceChildren(...items.map(([ok,title,detail,key])=>{
    const line=row(title,detail,key!=='sample'?button(ok?'查看':'修正',()=>go(key)):null);
    if(!ok)line.classList.add('warning');return line;
  }));
}
function parseCsv(text) {
  const records=[];let row=[],buf='',quote=false;
  for(let i=0;i<text.length;i++){
    const ch=text[i];
    if(ch==='"'){
      if(quote&&text[i+1]==='"'){buf+='"';i++;}else quote=!quote;
    }else if(!quote && (ch===','||ch==='\n'||ch==='\r')){
      row.push(buf);buf='';
      if(ch!==','){
        if(row.length>1||row[0].trim())records.push(row);row=[];
        if(ch==='\r'&&text[i+1]==='\n')i++;
      }
    }else buf+=ch;
  }
  if(quote)throw Error('CSV 引号没有闭合。');
  row.push(buf);if(row.length>1||buf.trim())records.push(row);
  const headers=(records.shift()||[]).map(k=>k.trim().toLowerCase());
  if(!records.length||headers.some(k=>!k)||new Set(headers).size!==headers.length||records.some(x=>x.length!==headers.length))throw Error('CSV 需要唯一的表头、至少一条记录，各行列数必须一致。');
  return {headers,rows:records};
}
function pick(kind){
  currentPicker=kind;const p=$('picker');p.value='';p.multiple=['layers','future'].includes(kind);
  p.accept=['metrics','project'].includes(kind)?'.json':['obs','evaluation'].includes(kind)?'.csv':'.tif,.tiff';p.click();
}
function observationPreview(){
  const area=$('csvPreview');area.replaceChildren();area.hidden=!obs?.rows;
  if(obs?.rows){area.append(row('观测预览','前 '+Math.min(4,obs.rows.length)+' 条记录'));table(area,obs.headers,obs.rows.slice(0,4));}
}
function loadScores(doc,name){
  const data=Object.entries(doc).filter(([k,v])=>Object.hasOwn(titles,k)&&v?.out_of_fold?.raw).map(([k,v])=>[k,v.out_of_fold.raw]);
  if(!data.length)throw Error('未找到受支持模型的折外评分。请选择单次结果中的 metrics.json。');
  const cols=Array.from(new Set(data.flatMap(([,v])=>Object.keys(v)))).filter(k=>data.some(([,v])=>Number.isFinite(v[k])));
  if(!cols.length)throw Error('该文件中没有可显示的数值评分。');
  const view=$('metricsView');
  view.replaceChildren(row(name,'独立查看 · 评分来自所选文件，未与当前配置匹配',button('更换',()=>pick('metrics'))));
  table(view,['算法',...cols],data.map(([id,m])=>[id,...cols.map(k=>Number.isFinite(m[k])?m[k].toFixed(5):'—')]));
  view.hidden=false;$('resultEmpty').hidden=true;go('result');
}
async function loadFiles(kind,files) {
  if(!files.length)return;
  try{
    if(['obs','metrics','project'].includes(kind)){
      const file=files[0];if(file.size>6*1024*1024)throw Error('预览仅接受 6 MiB 以内的文本文件。');
      const text=new TextDecoder('utf-8',{fatal:true}).decode(await file.arrayBuffer());
      if(kind==='obs'){
        obs={name:file.name,...parseCsv(text)};
        const fields=obs.headers.some(k=>k.startsWith('var_'));
        if(fields)document.querySelector('[name=mode][value=table]').checked=true;
        if(obs.headers.includes('presence')){$('response').value='binary';modelOptions();}
        observationPreview();
      }else{
        const doc=JSON.parse(text);if(!doc||typeof doc!=='object'||Array.isArray(doc))throw Error('需要 JSON 对象。');
        if(kind==='metrics'){loadScores(doc,file.name);status('已读取文件中的折外评分','ok');return;}
        if(typeof doc.observations!=='string'||!Object.hasOwn(responseTypes,doc.response||'presence')||!Array.isArray(doc.models)||!doc.models.every(k=>Object.hasOwn(titles,k)))throw Error('无法识别工程的观测、响应类型或模型列表。');
        if(dirty&&!window.confirm('打开工程会替换内存中的设置，是否继续？'))return;
        draft=doc;configFile=file.name;obs={name:nameOf(doc.observations)};layers=Array.isArray(doc.layers)?doc.layers.map(nameOf):[];
        scenarios=new Map(Object.entries(doc.scenarios||{}).filter(([,v])=>Array.isArray(v)).map(([key,v])=>[key,v.map(nameOf)]));
        extras={evaluation:nameOf(doc.evaluation),template:nameOf(doc.template),mask:nameOf(doc.mask)};
        $('response').value=doc.response||'presence';modelOptions(doc.models);
        for(const [id,value] of Object.entries({cv:doc.cv||'kfold',folds:doc.folds??5,workers:doc.workers??1,seed:doc.seed??42,pa:doc.pseudo_absence||'random',background:doc.background??10000,paCount:doc.pa_repetitions??1,fraction:doc.training_fraction??.8,dnn:doc.dnn_recipe||'inherit',ensemble:doc.ensemble||(category()?'EMmode':'EMmean'),alignment:doc.alignment||'strict'})){
          if($(id).tagName!=='SELECT'||Array.from($(id).options).some(o=>o.value===String(value)))$(id).value=value;
        }
        $('tune').checked=!!doc.tune;
        document.querySelector('[name=preset][value='+(doc.reference_options?'reference':'manual')+']').checked=true;
        document.querySelector('[name=mode][value='+(doc.table_columns?.length?'table':'raster')+']').checked=true;
        $('csvPreview').replaceChildren();$('csvPreview').hidden=true;dirty=false;go('data');
        if(doc.bigboss_options)modal('旧版预设',['此工程保存了旧版 Bigboss 设置。原型仅预览可识别字段，保留旧版设置需使用桌面应用。'],[['知道了',close,'primary']]);
        status('已读取工程字段，输入文件需重新选择');return;
      }
    }else if(['layers','future'].includes(kind)){
      const names=files.map(f=>f.name);
      if(names.length>24||names.some(n=>!/\.(tif|tiff)$/i.test(n))||new Set(names.map(n=>n.replace(/\.[^.]+$/,'').toLowerCase())).size!==names.length)throw Error('请选择不超过 24 个变量名唯一的 GeoTIFF 文件。');
      if(kind==='layers'){layers=names;scenarios.clear();}
      else{
        const label=$('scenarioName').value.trim();
        if(!label||scenarios.has(label)||label==='current'||!/^[\p{L}\p{N}_-]+$/u.test(label))throw Error('请输入未使用的中英文、数字、短横线或下划线名称。');
        if(mode()!=='raster'||names.length!==layers.length||!names.every(n=>layers.includes(n)))throw Error('请先选择当前环境层，并确保两期图层名称完全一致。');
        scenarios.set(label,names);
      }
    }else extras[kind]=files[0].name;
    dirty=true;update();status('已更新本地预览 · 尚未执行建模','ok');
  }catch(e){failure(e.message);}
}
function configPreview(){
  const data={observations:obs?.name||null,response:response(),models:models(),cv:$('cv').value,folds:Number($('folds').value),seed:Number($('seed').value),training_fraction:Number($('fraction').value),workers:Number($('workers').value),reference_options:preset()==='reference',dnn_recipe:$('dnn').value,tune:$('tune').checked,ensemble:$('ensemble').value};
  if(response()==='presence')Object.assign(data,{pseudo_absence:$('pa').value,background:Number($('background').value),pa_repetitions:Number($('paCount').value)});
  if(mode()==='raster')Object.assign(data,{layers,scenarios:Object.fromEntries(scenarios),alignment:$('alignment').value,mask:extras.mask||null,template:extras.template||null});
  else data.table_columns=(obs?.headers||[]).filter(k=>k.startsWith('var_'));
  data.evaluation=extras.evaluation||null;
  const box=element('textarea');box.readOnly=true;box.setAttribute('aria-label','当前设置摘录');box.value=JSON.stringify(data,null,2);
  modal('当前设置摘录',['仅供检查。浏览器只能保留选中文件的名称，完整工程请在桌面软件中保存。',box],[['全选',()=>{box.focus();box.select();}],['关闭',close,'primary']]);
}
function preview(how){
  if(how==='running'){
    const bar=element('progress');bar.setAttribute('aria-label','演示中的不确定进度');
    modal('训练进行中 · 状态演示',['此处演示运行任务的操作方式。未启动任何计算，也不会生成结果。',bar],[
      ['取消任务',()=>preview('cancel'),'danger'],['查看失败状态',()=>preview('error')],['结束演示',close,'primary']]);
  }else if(how==='cancel'){
    modal('取消训练 · 状态演示',['正式版会在当前计算单元结束后停止，并保留校验通过的折缓存。'],[
      ['返回演示',()=>preview('running')],['确认取消',()=>preview('stopped'),'danger']]);
  }else if(how==='stopped'){
    modal('已取消 · 状态演示',['本次没有产生模型。可返回调整当前设置。'],[['回到模型设置',()=>{close();go('model');},'primary']]);
  }else modal('训练发散 · 状态演示',['示例错误 SDMFLOW_NET_DIVERGED。请检查响应值范围和单位，必要时降低学习率。','正式版会停止无效拟合，失败任务不会发布结果。'],[['关闭',close],['查看 DNN 设置',()=>{close();go('model');},'primary']]);
}
function next(){
  if(page==='result')return pick('metrics');
  if(page==='scenario'){
    const missing=checks().filter(([ok])=>!ok);
    if(missing.length)return modal('仍需检查输入',missing.map(([,title,detail])=>title+' · '+detail),[['返回检查',()=>{close();go(missing[0][3]);},'primary']]);
    return preview('running');
  }
  go(pages[pages.indexOf(page)+1]);
}
choices('response',responseTypes);choices('cv',strategies);choices('dnn',recipes);
choices('workers',Object.fromEntries(Array.from({length:8},(_,i)=>[i+1,i?String(i+1):'1（串行）'])));
modelOptions();
all('[data-go]').forEach(b=>b.onclick=()=>go(b.dataset.go));
all('[data-pick]').forEach(b=>b.onclick=()=>pick(b.dataset.pick));
$('picker').onchange=e=>loadFiles(currentPicker,Array.from(e.target.files));
$('desk').onchange=e=>{
  dirty=true;
  if(e.target.id==='response'){modelOptions();status('响应类型已更新，模型与集成选项已重设');}
  update();
};
$('toggle').onclick=()=>inspector($('desk').classList.contains('closed'));
$('closeInspector').onclick=()=>{inspector(false);$('toggle').focus();};
wide.addEventListener('change',()=>{$('content').inert=false;inspector(wide.matches);});
$('save').onclick=configPreview;
$('guide').onclick=()=>modal('操作说明',['这是本地设计原型。打开 CSV 可预览字段，打开旧工程可查看主要设置。结果页支持读取已有 metrics.json。','Alt + 1 至 5 切换页面，Tab 移动焦点，Esc 收起弹窗或检查器。刷新后清空本次选择。'],[['知道了',close,'primary']]);
$('reset').onclick=()=>modal('新建工程',['将清空本次预览中的文件引用与设置。磁盘上的原文件保持不变。'],[['保留当前工程',close],['新建工程',()=>location.reload(),'primary']]);
$('next').onclick=next;$('task').onclick=()=>preview('running');$('close').onclick=close;
$('drop').ondragover=e=>{e.preventDefault();$('drop').classList.add('over');};
$('drop').ondragleave=()=>$('drop').classList.remove('over');
$('drop').ondrop=e=>{e.preventDefault();$('drop').classList.remove('over');const f=e.dataTransfer.files;if(f.length===1&&/\.csv$/i.test(f[0].name))loadFiles('obs',Array.from(f));else failure('请一次拖入一张 CSV 观测表。');};
document.addEventListener('keydown',e=>{
  if($('sheet').open)return;
  if(e.altKey&&/^[1-5]$/.test(e.key)){e.preventDefault();go(pages[Number(e.key)-1]);}
  if(e.key==='Escape'&&!$('desk').classList.contains('closed')){$('closeInspector').click();}
});
inspector(wide.matches);update();

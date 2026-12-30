import {api,query} from './api.js';
import {$,html,paint,dialog,tabular,message,nameOf} from './ui.js';

const number = n => Number.isFinite(n) ? Number(n.toPrecision(10)).toString() : '—';
const stem = path => nameOf(path).replace(/\.tiff?$/i,'');
const modes = {strict:'严格对齐',nearest:'最邻近重采样',bilinear:'双线性重采样'};

function report(items,project) {
  const ref=items.find(item=>item.reference);
  const grid=ref?.meta;
  const issues=[], notes=[];
  let needsAlignment=false, valueMetadata=false;
  const names=new Set();
  for (const item of items) {
    const {path,role,meta:m,error}=item;
    if (role==='变量') {
      const key=stem(path).toLowerCase();
      if (names.has(key)) issues.push(stem(path)+' 的变量名重复。');
      names.add(key);
    }
    if (error) { issues.push(nameOf(path)+' · '+error); continue; }
    const diffs=[];
    if (role==='模板' && m.epsg!==4326) issues.push('输出网格模板需为 EPSG:4326 经纬度栅格。');
    if (m.epsg!==4326) diffs.push('源栅格需要坐标转换');
    if (grid && !item.reference) {
      if (grid.epsg!==m.epsg) diffs.push('源坐标系不同');
      if (grid.width!==m.width || grid.height!==m.height) diffs.push('行列数不同');
      if (grid.dx!==m.dx || grid.dy!==m.dy) diffs.push('分辨率不同');
      if (['north','west','east','south'].some(k=>m[k]!==grid[k])) diffs.push('范围不同');
      if (['scale','offset','nodata'].some(k=>m[k]!==grid[k])) valueMetadata=true;
    }
    if (diffs.length) {
      notes.push(nameOf(path)+' · '+diffs.join('、'));
      needsAlignment=true;
    }
  }
  const gridText=grid ?
    '参考网格取自'+(ref.role==='模板'?'模板 ':'首个环境图层 ')+nameOf(ref.path)+'。当前方式为'+modes[project.alignment]+'。' :
    '参考网格读取失败，无法完成图层间比较。';
  const rows=items.map(({path,role,meta:m,reference})=>[
    html`<b title="${path}">${stem(path)}</b><small>${role}${reference?' · 参考':''}</small>`,
    m?html`EPSG:${m.epsg}<br>${m.width} × ${m.height}`:'读取失败',
    m?html`${number(m.dx)}<br>${number(m.dy)}`:'—',
    m?html`${number(m.west)} ～ ${number(m.east)}<br>${number(m.south)} ～ ${number(m.north)}`:'—',
    m?number(m.scale)+' / '+number(m.offset):'—',number(m?.nodata)
  ]);
  return html`<p>${gridText}</p>
    ${issues.map(note=>message(note,'bad'))}
    ${!issues.length && !notes.length && message('所查图层的网格元数据一致。','good')}
    ${notes.length>0 && html`<div class="notice warn">
      ${notes.map(note=>html`<p>${note}</p>`)}
      ${needsAlignment && project.alignment==='strict' && html`<p>严格对齐可能无法运行。请核对输入，或在工程中选择合适的重采样方式。</p>`}
    </div>`}
    ${tabular(['图层','源坐标系 / 列 × 行','分辨率（°）\n横向 / 纵向','范围（°）\n西至东 / 南至北','比例 / 偏移','NoData'],rows)}
    <small>范围和分辨率按 EPSG:4326 输出网格表示，投影源为近似换算。分类变量与掩膜使用最邻近重采样，连续变量可选双线性重采样。此次核查不会修改工程或输入。</small>
    <small>${valueMetadata && '部分图层的比例、偏移或 NoData 编码不同。'}物理值 = 原始值 × 比例 + 偏移。单位请核对数据源说明。NoData 保留为缺失，“—”表示未返回可用数值。</small>`;
}

export function inspectRaster(project) {
  const items=project.layers.map((path,i)=>({path,role:'变量',reference:!project.template&&i===0}));
  if (project.template) items.unshift({path:project.template,role:'模板',reference:true});
  if (project.mask) items.push({path:project.mask,role:'掩膜'});
  const d=dialog('核查图层元数据',html`<div id="raster-result" class="stack" aria-live="polite">正在读取图层…</div>`,'完成',true);
  d.classList.add('raster-dialog');
  $('footer [data-dismiss]',d).hidden=true;
  const output=$('#raster-result',d);
  const controller=new AbortController();
  d.onclose=()=>controller.abort();
  let index=0, completed=0;
  async function read() {
    while (d.open && index<items.length) {
      const item=items[index++];
      try {
        item.meta=await api('raster?'+query({path:item.path}),{signal:controller.signal});
      } catch(error) {
        if (controller.signal.aborted) return;
        item.error=error.message;
      }
      output.textContent='已读取 '+(++completed)+' / '+items.length+' 项';
    }
  }
  Promise.all([read(),read(),read()]).then(()=>{
    if (d.open) paint(output,report(items,project));
  }).catch(error=>{if (d.open) paint(output,message(error.message,'bad'));});
}

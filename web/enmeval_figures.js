import {$,html,paint,list,fmt,option,tabular,dialog,message} from './ui.js';
import {api,runPath,query} from './api.js';

const concise=n=>Number.isFinite(n)?String(Number(n.toPrecision(4))):'—';

export function similarityMarkup(info) {
  if (!info?.status && !info?.reason && !list(info?.groups).length) return '';
  const groups=list(info.groups),source=info.reference==='background'?'背景点':'发生记录';
  return html`<section class="panel stack" id="enm-similarity">
    <div class="row split"><h2>分区环境相似性</h2>
      ${groups.length>0 && html`<label>参照分区<select id="enm-sim-fold">
        ${groups.map(g=>option(g.fold,'分区 '+g.fold+(g.reason?' · 不可用':''),groups[0].fold))}
      </select></label>`}</div>
    <small>以所选分区的${source}为参照，比较该区外的发生点和背景点。MESS 小于 0 表示至少一个环境变量超出参照范围。</small>
    ${info.reason && message(info.reason,'warn')}
    ${groups.length>0 && html`<div id="enm-sim-body" class="stack"></div>`}
  </section>`;
}

function histogram(group,width) {
  const bins=list(group?.bins).filter(b=>[b.lo,b.hi,b.count].every(Number.isFinite));
  if (group?.reason || !bins.length) return message(group?.reason || '该分区没有可比较的样本。','warn');
  const w=Math.max(260,Math.min(750,width)),left=51,span=w-left-29;
  const peak=Math.max(1,...bins.map(b=>b.count)),step=span/bins.length;
  const x=i=>left+step*i, y=n=>190-n*150/peak;
  const zero=bins.findIndex(b=>b.lo>=0);
  const labels=[0,bins.length];
  if (zero>0 && step*zero>=57 && step*(bins.length-zero)>=57) labels.push(zero);
  return html`<p aria-live="polite">参照 ${fmt(group.reference_n)} 条，比较 ${fmt(group.n)} 条，
    <b>超出范围 ${fmt(group.outside)} 条</b>。取值 ${concise(group.min)} 至 ${concise(group.max)}。</p>
    <div class="chart-scroll"><svg role="img" aria-label="分区 ${group.fold} 的 MESS 频数分布" viewBox="0 0 ${w} 248">
      <text x="${left}" y="19">样本数</text>
      ${[...new Set([0,Math.round(peak/2),peak])].map(n=>html`
        <line x1="${left}" y1="${y(n)}" x2="${x(bins.length)}" y2="${y(n)}"></line>
        <text x="${left-6}" y="${y(n)+4}" text-anchor="end">${n}</text>`)}
      ${bins.map((b,i)=>html`<rect x="${x(i)+.5}" y="${y(b.count)}" width="${Math.max(.1,step-1)}"
        height="${190-y(b.count)}" class="${b.hi<=0?'outside':'inside'}">
        <title>${concise(b.lo)} 至 ${concise(b.hi)} · ${fmt(b.count)} 条</title></rect>`)}
      ${zero>0 && html`<line x1="${x(zero)}" x2="${x(zero)}" y1="32" y2="194" class="zero"></line>`}
      ${labels.map(i=>html`<text x="${x(i)}" y="209" text-anchor="middle">${concise(i===bins.length?bins.at(-1).hi:bins[i].lo)}</text>`)}
      <text x="${left+span/2}" y="235" text-anchor="middle">MESS 区间</text></svg></div>
    <small>每根柱表示一个分箱的样本数。负值以橙色显示，负值与非负值的分箱跨度可能不同。</small>
    <details class="extra"><summary>各区间的样本数</summary>
      ${tabular(['下界','上界','样本数'],bins.map(b=>[b.lo,b.hi,fmt(b.count)]))}</details>`;
}

export function mountSimilarity(info) {
  const select=$('#enm-sim-fold'),box=$('#enm-sim-body');
  if (!select || !box) return;
  let last;
  function render() {
    last=box.clientWidth;
    const open=$('details',box)?.open;
    paint(box,histogram(info.groups[select.selectedIndex],last));
    const details=$('details',box);
    if (details && open) details.open=true;
  }
  select.onchange=render;
  render();
  const observer=new ResizeObserver(()=>{if (box.clientWidth!==last) render();});
  observer.observe(box);
  return ()=>observer.disconnect();
}

const tones=['#166cd4','#c35114','#108570','#8952bf','#b23e74','#19889a','#a16a1b','#647cc2'];
const color=k=>k?tones[(k-1)%tones.length]:'#808894';
const roleNames={background:'背景点',occurrence:'发生点',testing:'独立测试点'};
const foldName=k=>k?'分区 '+k:'0 · 共享或未分区';

// Only groups.csv has this fixed, entirely numeric/role schema. Read incrementally.
async function readGroups(id,path,signal) {
  const response=await api(runPath(id,'/file?'+query({path})),{stream:true,signal});
  const reader=response.body.pipeThrough(new TextDecoderStream()).getReader();
  const groups=new Map(),points=[];
  let seed=1307;
  let header=false,rest='',total=0,valid=0,west=Infinity,east=-Infinity,
    left=Infinity,right=-Infinity,north=-Infinity,south=Infinity;
  function row(line) {
    if (!line) return;
    if (!header) {
      if (line!=='row,source_row,role,longitude,latitude,cell,fold') throw new Error('分区表字段与当前版本不符，请查看分区归属原表。');
      header=true;
      return;
    }
    const [, ,kind,x,y,,key]=line.split(',');
    const role=kind==='validation'?'testing':kind;
    const fold=Number(key),lon=Number(x),lat=Number(y);
    if (!Object.hasOwn(roleNames,role) || !Number.isSafeInteger(fold) || !key || fold<0) throw new Error('分区表含无效的角色或组号。');
    if (!groups.has(fold)) groups.set(fold,{fold,occurrence:0,background:0,testing:0,missing:0});
    const g=groups.get(fold);
    total++;
    g[role]++;
    if (!x || !y || !Number.isFinite(lon) || !Number.isFinite(lat) || Math.abs(lat)>90 || Math.abs(lon)>360) {
      g.missing++;
      return;
    }
    valid++;
    const wrapped=((lon%360)+360)%360;
    west=Math.min(west,lon); east=Math.max(east,lon);
    left=Math.min(left,wrapped); right=Math.max(right,wrapped);
    north=Math.max(north,lat); south=Math.min(south,lat);
    // Bound drawing cost for large background tables. Counts above always include all records.
    const cap=150000;
    seed=(Math.imul(1664525,seed)+1013904223)>>>0;
    const index=valid<=cap?valid-1:Math.floor(seed*valid/4294967296);
    if (index<cap) points[index]={lon,lat,fold,role};
  }
  try {
    for (;;) {
      const {done,value}=await reader.read();
      if (done) break;
      const lines=(rest+value).split(/\r?\n/);
      rest=lines.pop();
      lines.forEach(row);
    }
    row(rest.trim());
  } finally {reader.releaseLock();}
  const wrap=east-west>180 && right-left<east-west;
  return {groups:[...groups.values()].sort((a,b)=>a.fold-b.fold),points,total,valid,
    west:wrap?left:west,east:wrap?right:east,wrap,north,south};
}

function drawPoints(canvas,data,key,role) {
  const {west,east,north,south,wrap}=data;
  const w=canvas.clientWidth,h=Math.max(240,Math.min(430,Math.round(w*.57)));
  const ratio=Math.min(3,window.devicePixelRatio || 1);
  canvas.width=w*ratio; canvas.height=h*ratio;
  canvas.style.height=h+'px';
  const ctx=canvas.getContext('2d');
  ctx.scale(ratio,ratio);
  const x=n=>64+(east===west ? .5 : (n-west)/(east-west))*(w-100);
  const y=n=>20+(north===south ? .5 : (north-n)/(north-south))*(h-55);
  const css=getComputedStyle(canvas);
  ctx.fillStyle=css.color;ctx.strokeStyle=css.getPropertyValue('--line');
  ctx.font='12px system-ui, sans-serif';
  const ticks=(a,b)=>a===b?[a]:w<390?[a,b]:[a,(a+b)/2,b];
  const label=v=>Number(v.toFixed(3))+'°';
  ctx.textAlign='center';
  for (const n of ticks(west,east)) {
    ctx.beginPath();ctx.moveTo(x(n),17);ctx.lineTo(x(n),h-30);ctx.stroke();
    ctx.fillText(label(n>180?n-360:n),x(n),h-9);
  }
  ctx.textAlign='right';
  for (const n of ticks(south,north)) {
    ctx.beginPath();ctx.moveTo(60,y(n));ctx.lineTo(w-30,y(n));ctx.stroke();
    ctx.fillText(label(n),54,y(n)+4);
  }
  let count=0;
  for (const kind of Object.keys(roleNames)) {
    if (role && kind!==role) continue;
    for (const p of data.points) {
      if (p.role!==kind || key!=='' && p.fold!==Number(key)) continue;
      const px=x(wrap?((p.lon%360)+360)%360:p.lon),py=y(p.lat);
      const ink=color(p.fold);
      if (kind==='background') {
        ctx.strokeStyle=ink;
        ctx.strokeRect(px-1.6,py-1.6,3.2,3.2);
      } else {
        ctx.beginPath();
        if (kind==='testing') {ctx.moveTo(px,py-5);ctx.lineTo(px-4.5,py+3);ctx.lineTo(px+4.5,py+3);ctx.closePath();}
        else ctx.arc(px,py,3.3,0,Math.PI*2);
        ctx.fillStyle=ink;ctx.fill();ctx.strokeStyle=css.getPropertyValue('--paper');ctx.stroke();
      }
      count++;
    }
  }
  return count;
}

function setupPoints(box,data,info) {
  const {groups,total,valid}=data;
  const independent=info?.validation_source==='independent_groups'||info?.partitions==='user'&&info.testing>0;
  const roles=independent?{...roleNames,testing:'独立验证点'}:roleNames;
  if (!total) return paint(box,message('分区表没有记录。'));
  const many=groups.length>200;
  paint(box,html`<div class="stack" id="enm-points">
    <div class="fields">
      <label>分区${many?html`<input id="enm-point-fold" type="number" min="0" step="1" placeholder="全部，输入编号筛选">`:
        html`<select id="enm-point-fold"><option value="">全部分区</option>
          ${groups.map(g=>option(g.fold,foldName(g.fold),''))}</select>`}</label>
      ${valid>0 && html`<label>记录类型<select id="enm-point-role">
        <option value="">全部类型</option>${Object.entries(roles).map(([k,v])=>option(k,v,''))}</select></label>`}
    </div>
    ${valid?html`<small>横轴为经度，纵轴为纬度。● 发生点　□ 背景点　▲ ${roles.testing}</small>
      <canvas id="enm-point-canvas" role="img" aria-label="地理坐标与分区，分区颜色见下方计数表"></canvas>
      <small id="enm-point-status" aria-live="polite"></small>
      ${valid>data.points.length && message('记录较多，点图按固定种子抽样显示 15 万条有效坐标。表格仍统计全部记录。','warn')}
      ${groups.length>9 && html`<small>分区较多，颜色重复使用。请选择分区单独查看。</small>`}`:
      message('没有可用的经纬度，按原表列出分区归属和记录数量。','warn')}
    <div id="enm-point-counts"></div>
    <small>表格按分区统计全部记录，不受图中类型筛选影响。坐标缺失的记录仅计入表格。</small>
  </div>`);
  const fold=$('#enm-point-fold',box),role=$('#enm-point-role',box);
  const canvas=$('canvas',box);
  let lastWidth;
  function render() {
    const key=fold.value;
    if (canvas) {
      lastWidth=canvas.clientWidth;
      const count=drawPoints(canvas,data,key,role.value);
      $('#enm-point-status',box).textContent='当前绘制 '+fmt(count)+' 条。全表 '+fmt(total)+' 条，其中 '+fmt(valid)+' 条具有有效坐标。';
    }
    const visible=groups.filter(g=>key==='' || g.fold===Number(key));
    paint($('#enm-point-counts',box),html`${visible.length>200&&message('仅列出前 200 个分区，指定分区编号可查看其余分区。')}
      ${visible.length?tabular(['分区','发生点','背景点',roles.testing,'坐标无效'],visible.slice(0,200).map(g=>[
        html`<span class="enm-chip" style="background:${color(g.fold)}"></span> ${foldName(g.fold)}`,
        fmt(g.occurrence),fmt(g.background),fmt(g.testing),fmt(g.missing)])):message('没有该分区。')}`);
  }
  fold.oninput=render;
  if (role) role.onchange=render;
  render();
  if (!canvas) return;
  const observer=new ResizeObserver(()=>{if (canvas.clientWidth!==lastWidth) render();});
  observer.observe(canvas);
  return ()=>observer.disconnect();
}

export async function pointsDialog(id,file,info) {
  if (file?.path!=='groups.csv') throw new Error('未找到该任务的分区表。');
  const modal=dialog('分区点图',message('正在读取分区归属与经纬度…'),'关闭',true);
  $('footer [data-dismiss]',modal).hidden=true;
  const box=$('.dialog-body',modal),abort=new AbortController();
  let cleanup;
  modal.addEventListener('close',()=>{abort.abort();cleanup?.();},{once:true});
  try {
    const data=await readGroups(id,file.path,abort.signal);
    if (modal.open) cleanup=setupPoints(box,data,info);
  } catch (error) {
    abort.abort();
    if (modal.open) paint(box,message(error.message,'bad'));
  }
}

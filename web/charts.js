import {api,query,runPath} from './api.js';
import {$,html,paint,dialog,option,message,nameOf,fmt,list} from './ui.js';
import {viewTable} from './results.js';

const numeric = str => String(str ?? '').trim()!=='' && Number.isFinite(Number(str)) ? Number(str) : null;
const concise = v => Number(v.toPrecision(5)).toString();
const range = (values,lo=Infinity,hi=-Infinity) => {
  for (const n of values) {lo=Math.min(lo,n);hi=Math.max(hi,n);}
  return [lo,hi];
};
const scale = ([lo,hi],start,end) => value => lo===hi ? (start+end)/2 : start+(value-lo)/(hi-lo)*(end-start);
const ticks = ([lo,hi]) => lo===hi ? [lo] : Array.from({length:5},(_,i)=>lo+(hi-lo)*i/4);
const title = text => text.length>15?text.slice(0,13)+'…':text;

function importancePlot(rows, label='') {
  const data=new Map();
  for (const r of rows) {
    if (!data.has(r.variable)) data.set(r.variable,[]);
    data.get(r.variable).push(r.score);
  }
  const groups=Array.from(data,([name,all])=>{
    const values=all.filter(v=>v!=null);
    const mean=values.length?values.reduce((a,b)=>a+b,0)/values.length:null;
    return {name,values,mean,total:all.length};
  });
  const valid=groups.flatMap(g=>g.values);
  if (!valid.length) return message('当前模型没有可用的重要性分数。请检查置换设置与常量预测。','warn');
  const domain=range(valid,0,0), x=scale(domain,168,515);
  const height=groups.length*35+64;
  return html`<div class="chart-scroll" tabindex="0" aria-label="变量重要性图">
    <svg viewBox="0 0 644 ${height}" role="img" aria-label="${label || '各变量重要性均值和有效置换次数'}">
      ${ticks(domain).map(v=>html`<line x1="${x(v)}" x2="${x(v)}" y1="20" y2="${height-30}"/>
        <text x="${x(v)}" y="${height-8}" text-anchor="middle">${concise(v)}</text>`)}
      ${groups.map((g,i)=>{
        const y=35*i+30;
        return html`<g><title>${g.name}　${g.mean ?? '未定义'}</title>
          <text x="153" y="${y+4}" text-anchor="end">${title(g.name)}</text>
          ${g.mean!=null && html`<rect x="${Math.min(x(0),x(g.mean))}" y="${y-7}"
            width="${Math.abs(x(g.mean)-x(0))}" height="14" rx="3"/>`}
          ${g.values.map(v=>html`<circle cx="${x(v)}" cy="${y}" r="2.5"><title>${v}</title></circle>`)}
          <text x="540" y="${y+4}">${g.mean==null?'—':concise(g.mean)}${label?'':' ('+g.values.length+'/'+g.total+')'}</text>
        </g>`;
      })}
    </svg></div>
    <small>${label?'当前展示 Java Maxent 的'+label+'原始值，缺失项标为“—”。':'条形为有效重复的算术均值，点为各次原始置换分数。括号为有效次数与总次数。分数为 1 减相关系数，未定义值不计入均值。'}</small>`;
}

function observedTicks(values) {
  const ticks=[...new Set(values)].sort((a,b)=>a-b);
  return ticks.length<=5?ticks:[0,1,2,3,4].map(i=>ticks[Math.round((ticks.length-1)*i/4)]);
}
function curvePlot(rows,discreteX,discreteY) {
  const discrete=discreteX || discreteY;
  const valid=rows.filter(r=>r.x!=null && r.y!=null);
  if (!valid.length) return message('没有可绘制的预测值。缺失值未替换为零。','warn');
  const xd=range(valid.map(r=>r.x)), yd=range(valid.map(r=>r.y));
  const x=scale(xd,96,605), y=scale(yd,260,42);
  let points='',join=false;
  for (const r of rows) {
    if (r.x==null || r.y==null) {join=false;continue;}
    points+=(join?'L':'M')+x(r.x)+','+y(r.y)+' ';
    join=true;
  }
  return html`<div class="chart-scroll" tabindex="0" aria-label="响应曲线">
    <svg viewBox="0 0 660 325" role="img" aria-label="横轴为变量取值，纵轴为预测值">
      <text x="96" y="18">预测值</text>
      ${(discreteY?observedTicks(valid.map(r=>r.y)):ticks(yd)).map(v=>html`<line x1="96" x2="605" y1="${y(v)}" y2="${y(v)}"/>
        <text x="86" y="${y(v)+4}" text-anchor="end">${concise(v)}</text>`)}
      ${(discreteX?observedTicks(valid.map(r=>r.x)):ticks(xd)).map(v=>html`<text x="${x(v)}" y="283" text-anchor="middle">${concise(v)}</text>`)}
      <text x="350" y="314" text-anchor="middle">变量取值</text>
      ${!discrete && html`<path d="${points}"/>`}
      ${valid.map(r=>html`<circle cx="${x(r.x)}" cy="${y(r.y)}" r="${discrete?3.5:2}">
        <title>值 ${r.x} · 预测 ${r.y}</title></circle>`)}
    </svg></div>
    <small>共 ${fmt(rows.length)} 行，${fmt(valid.length)} 个有效点。${discrete?'离散数据按原始取值显示。':'按文件中原始点顺序连接，缺失处断开。'}图中预测描述模型响应，不用于推断因果。</small>`;
}

export function viewPlot(id,file) {
  const path=file.path;
  const grouped=nameOf(path).startsWith('group_');
  const importance=path.endsWith('importance.csv');
  const d=dialog(importance?'置换变量重要性':'单变量响应曲线',html`
    <small>来源 · ${path}</small><div class="fields" id="plot-controls"></div>
    <div id="plot-chart" class="stack" aria-live="polite">正在读取结果表…</div>`,'查看原始表',true);
  const controller=new AbortController(), signal=controller.signal;
  const output=$('#plot-chart',d);
  $('footer [data-dismiss]',d).textContent='关闭';
  d.onclose=()=>controller.abort();
  $('form',d).onsubmit=e=>{
    e.preventDefault();
    d.close();
    viewTable(id,path,file.size);
  };
  async function load() {
    const config=await api(runPath(id,'/config'),{signal});
    const settings=config.project, enm=config.kind==='enmeval';
    if (enm && importance) $('h2',d).textContent='Maxent 变量贡献与置换重要性';
    if (enm && !importance && settings.enmeval?.curve_type!=null) {
      const fixed={min:'最小值',max:'最大值',median:'中位数',mean:'均值'};
      const method=settings.enmeval.curve_type===2?'逐条替换发生点与背景点的当前变量，预测后取均值。':
        '其他连续变量固定为'+(fixed[settings.curve_fixed] || '均值')+'，分类变量取众数。';
      $('.dialog-body small',d).textContent='来源 · '+path+'。'+method+' 连续变量范围向两端各扩展 '+
        concise((settings.enmeval.curve_expansion??.025)*100)+'%。';
    }
    const byModel=new Map();
    let offset=0;
    while (d.open) {
      const table=await api(runPath(id,'/table?'+query({path,offset,limit:300})),{signal});
      const key = name => table.headers.indexOf(name);
      const metric=key(enm?'contribution':grouped?'importance':'one_minus_correlation');
      const permutation=key('permutation_importance');
      const variable=key('variable'), model=key(enm?'id':'model'), x=key(enm?'x':'value'), y=key('prediction');
      if (variable===-1 || (!grouped && model===-1) || (importance?metric<0:(x<0||y<0))) {
        throw new Error('字段与当前图表不兼容，请查看原始表。');
      }
      for (const row of table.rows) {
        const name=grouped?'所选集合组':row[model];
        if (!byModel.has(name)) byModel.set(name,[]);
        byModel.get(name).push({variable:row[variable],x:numeric(row[x]),y:numeric(row[y]),score:numeric(row[metric]),permutation:numeric(row[permutation])});
      }
      offset+=table.rows.length;
      if (!table.rows.length || !table.truncated) break;
      output.textContent='正在读取结果表，已读取 '+fmt(offset)+' 行。';
    }
    if (!d.open) return;
    if (!byModel.size) {paint(output,message('此结果表没有数据行，请核对计算设置。'));return;}
    const names=Array.from(byModel.keys());
    paint($('#plot-controls',d),html`<label>${enm?'候选编号':'模型'}<select id="plot-model">
      ${names.map(name=>option(name,name,names[0]))}</select></label>
      ${enm&&importance&&html`<label>展示指标<select id="plot-importance-metric">
        <option value="score">变量贡献</option><option value="permutation">置换重要性</option></select></label>`}
      ${!importance && html`<label>环境预测变量<select id="plot-variable"></select></label>`}`);
    const model=$('#plot-model',d),variable=$('#plot-variable',d);
    function draw() {
      const rows=byModel.get(model.value);
      if (importance && enm) {
        const control=$('#plot-importance-metric',d);
        return paint(output,importancePlot(rows.map(r=>({...r,score:r[control.value]})),control.selectedOptions[0].textContent));
      }
      if (importance) return paint(output,importancePlot(rows));
      const subset=rows.filter(row=>row.variable===variable.value);
      paint(output,curvePlot(subset,list(settings.categorical).includes(variable.value),
        ['ordinal','multiclass'].includes(settings.response)));
    }
    model.onchange=()=>{
      if (variable) {
        const labels=Array.from(new Set(byModel.get(model.value).map(r=>r.variable)));
        const selected=labels.includes(variable.value)?variable.value:labels[0];
        paint(variable,labels.map(v=>option(v,v,selected)));
      }
      draw();
    };
    if (variable) variable.onchange=draw;
    if (importance&&enm) $('#plot-importance-metric',d).onchange=draw;
    model.onchange();
  }
  load().catch(error=>{ if (d.open && !signal.aborted) paint(output,message(error.message,'bad')); });
}

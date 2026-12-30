import {api,download,query} from './api.js';
import {$,html,paint,dialog,ask,tabular,message,fmt,entries,list,nameOf,pieces} from './ui.js';
import {variables} from './advanced.js';
import {initSketch,sketchMarkup} from './sketch.js';

export function areaEntry(s) {
  if (s.table) return '';
  return html`<section class="panel stack">
    <div class="row split"><h2>可达区</h2><div class="row">
      ${s.areaUndo && html`<button class="link" id="area-undo" data-act="area-undo">撤销采用</button>`}
      <button id="area-open" class="utility" data-act="area-open">${s.editor?.method?'继续编辑可达区':'设置可达区'}</button>
      ${String(s.project.mask||'').startsWith('derived/') && html`<button class="link" data-act="area-archive">区域 ZIP</button>`}
    </div></div>
    ${s.editor?.method && html`<small>已保留本工程的地理编辑记录。重新生成并确认后才更新掩膜。</small>`}
    <small>${s.areaUndo?'已采用派生的研究区掩膜与保留记录。撤销可恢复原表及原掩膜。':
      '根据发生点、指定边界或手绘多边形生成掩膜和保留记录。先查看排除情况，再决定是否应用。'}</small>
  </section>`;
}
export function rangeEntry(s) {
  return html`<div class="row split">
    <button id="range-estimate" class="link" data-act="range-open">估计空间自相关范围</button>
    ${s.rangeUndo && html`<button class="link" id="range-undo" data-act="range-undo">撤销采用的边长</button>`}
  </div>`;
}
const decimal=(v,n=4)=>Number.isFinite(v)?String(Number(v.toFixed(n))):'—';
const num=(name,text,value='',min=0,max='',step='any')=>html`<label>${text}<input type="number" name="${name}"
  value="${value}" min="${min}" max="${max}" step="${step}"></label>`;
function number(data,key,required=true) {
  const value=data.get(key);
  if (value==null || !String(value).trim()) {
    if (required) throw new Error('请补全当前方法所需的数值。');
    return undefined;
  }
  if (!Number.isFinite(Number(value))) throw new Error('请输入有限数值。');
  return Number(value);
}

// Diagnostics remain provisional. Invalidate both the preview and its action on edits.
function review(project,kind,config) {
  return new Promise(resolve=>{
    const d=dialog(config.title,html`<div class="stack" id="spatial-options">${config.controls}</div>
      <div class="stack" id="${kind}-result" aria-live="polite"></div>`,config.button,true);
    d.classList.add('spatial-dialog');
    const form=$('form',d), submit=$('[type=submit]',d), result=$('#'+kind+'-result',d);
    const apply=document.createElement('button');
    submit.id=kind+'-preview';
    apply.id=kind+'-apply';
    apply.type='button';
    apply.className='primary';
    apply.textContent=config.apply;
    $('footer',d).append(apply);
    let request, approved=null, payload;
    function invalidate() {
      request?.abort();
      approved=null;
      apply.hidden=true;
      submit.disabled=false;
      submit.className='primary';
      result.replaceChildren();
    }
    invalidate();
    const options=config.bind(d,invalidate);
    if (kind==='area') {
      const save=document.createElement('button');
      save.id='area-save';
      save.type='button';
      save.className='utility';
      save.textContent='保留草图';
      save.onclick=()=>{
        const editor=config.snapshot();
        d.close();
        resolve({editor});
      };
      submit.before(save);
      $('footer [data-dismiss]',d).textContent='放弃修改';
      const initial=JSON.stringify(config.snapshot());
      const leave=async ()=>{
        if (JSON.stringify(config.snapshot())===initial) return d.close();
        if (await ask('保留本次区域编辑？','保留草图会把当前边界和设置放回草稿，不会直接采用掩膜。需要放弃时可返回后选择“放弃修改”。','保留草图')) save.click();
      };
      $('header [data-dismiss]',d).onclick=leave;
      d.oncancel=e=>{e.preventDefault();leave();};
    }
    $('#spatial-options',d).addEventListener('input',invalidate);
    form.onsubmit=async event=>{
      event.preventDefault();
      invalidate();
      const ctrl=request=new AbortController();
      try {
        payload=options(new FormData(form));
        submit.disabled=true;
        result.textContent='正在计算，请稍候…';
        const value=await api(config.path,{method:'POST',json:{project,options:payload},signal:ctrl.signal});
        if (!d.open || ctrl.signal.aborted || request!==ctrl) return;
        paint(result,config.render(value));
        approved=config.patch(value);
        apply.hidden=!approved;
        if (approved) submit.className='utility';
      } catch(error) {
        if (ctrl.signal.aborted) return;
        paint(result,message((error.code?error.code+' · ':'')+error.message,'bad'));
      } finally {
        if (d.open && request===ctrl && !ctrl.signal.aborted) {
          submit.disabled=false;
          result.scrollIntoView({block:'nearest'});
        }
      }
    };
    apply.onclick=()=>{
      if (!approved) return;
      try {
        if (JSON.stringify(options(new FormData(form)))!==JSON.stringify(payload)) {
          invalidate();
          throw new Error('设置已改变，请重新计算。');
        }
        const patch=kind==='area'?{patch:approved,editor:config.snapshot()}:approved;
        d.close();
        resolve(patch);
      } catch(error) {paint(result,message(error.message,'bad'));}
    };
    d.onclose=()=>{request?.abort();resolve(null);};
    result.onclick=async e=>{
      const link=e.target.closest('[data-derived]');
      if (!link) return;
      const path=link.dataset.derived;
      try {await download('derived/file?'+query({path}),nameOf(path));}
      catch(error) {$('.inline-error',d).textContent=error.message;}
    };
  });
}

function rangeSummary(value) {
  const ranges=list(value.ranges), suggested=value.suggested_block_km;
  const available=Number.isFinite(suggested)&&suggested>0&&suggested<=20040;
  return html`<h3>空间范围估计</h3>
    ${available?message('建议网格边长 '+decimal(suggested,6)+' km。采用时切换为空间网格分块，清除原分组、缓冲和指定掩码列，验证重复设为 1，保留设置的折数。','good'):
      message('本次没有可采用的边长建议。请核对采样覆盖、距离分箱和各变量的诊断。','warn')}
    <small>可用样本 ${fmt(value.eligible_samples)} 条，实际抽取 ${fmt(value.sample_size)} 条。有效范围 ${fmt(value.valid_ranges)} 项。距离分箱宽度 ${decimal(value.bin_width_km)} km。</small>
    ${value.note && html`<small>${value.note}</small>`}
    ${tabular(['变量','范围（km）','样本对','有效距离组','加权 R²','状态'],ranges.map(r=>[
      r.variable,decimal(r.range_km),r.pairs,r.supported_bins,decimal(r.weighted_r2),
      r.status==='ok'?'可估计':r.reason||'未能估计']))}
    ${ranges.filter(r=>r.bins?.length).map(r=>html`<details class="extra"><summary>${r.variable} · 半方差明细</summary>
      ${tabular(['距离组','样本对','距离（km）','半方差'],r.bins.map(b=>[b.bin,b.pairs,decimal(b.distance_km),decimal(b.semivariance,7)]))}</details>`)}`;
}

export function estimateRange(p) {
  const names=variables(p).filter(v=>!list(p.categorical).includes(v));
  return review(p,'range',{
    title:'估计空间自相关范围',button:'估计范围',apply:'采用建议边长',path:'spatial-range',
    controls:html`
      <small>使用抽样半方差随地理距离的变化估计空间相关尺度。结果供选择网格边长时参考，不会自动修改分折。</small>
      <div class="fields">
        <label>估计对象<select name="source" id="range-source"><option value="environment">环境预测变量</option>
          <option value="response">响应值</option><option value="residual">已有残差列</option></select></label>
        ${num('sample_size','抽样记录数',512,1,1024,1)}
        ${num('bins','距离分箱数',12,6,32,1)}
        ${num('max_lag_km','最大距离（km，留空自动）','',0,20038)}
      </div>
      <div id="range-variables"><h3>环境预测变量</h3>
        <small>留空使用所有适用变量。</small>
        <div class="pick-grid">${names.map(name=>html`<label class="choice">
          <input type="checkbox" name="variables" value="${name}">${name}</label>`)}</div>
      </div>
      <label id="range-column" hidden>记录表列名（可选）<input name="column" placeholder="留空自动匹配响应或残差列"></label>`,
    bind:d=>{
      const source=$('#range-source',d);
      source.onchange=()=>{
        $('#range-column',d).hidden=source.value==='environment';
        $('#range-variables',d).hidden=source.value!=='environment';
      };
      return data=>{
        const source=data.get('source');
        const out={source,sample_size:number(data,'sample_size'),bins:number(data,'bins')};
        const lag=number(data,'max_lag_km',false);
        if (lag!=null) {
          if (lag<=0) throw new Error('请填写正的最大距离，或留空使用自动范围。');
          out.max_lag_km=lag;
        }
        if (source==='environment') {
          const selected=data.getAll('variables');
          if (selected.length) out.variables=selected;
        }
        const column=data.get('column').trim();
        if (source!=='environment' && column) out.column=column;
        return out;
      };
    },
    render:rangeSummary,
    patch:value=>{
      const km=value.suggested_block_km;
      return Number.isFinite(km)&&km>0&&km<=20040?
        {cv:'grid',cv_block_km:km,cv_buffer_km:0,cv_group:null,calibration_column:null,cv_repetitions:1}:null;
    }
  });
}

function areaSummary(result) {
  const links={mask:'掩膜 GeoTIFF',accepted:'保留记录 CSV',excluded:'排除记录 CSV',geometry:'掩膜边界 GeoJSON',provenance:'来源与参数 JSON'};
  const groups=['来源发生点','锚定像元','区域内像元','全部有效像元','保留记录','排除记录','近似面积（km²）'];
  const row=[result.source_presences,result.anchor_cells,result.included_cells,result.valid_cells,
    result.accepted_rows,result.excluded_rows,decimal(result.area_km2)];
  return html`<h3>区域诊断</h3>
    ${tabular(groups,[row])}
    <small>网格 ${result.grid?.width} × ${result.grid?.height} 像元 · EPSG:${result.output_epsg}
      ${result.geometry_kind==='mask_cell_runs'?' · 已生成栅格掩膜边界':result.geometry_kind==='rectangle_limit'?' · 超出边界表示上限':''}</small>
    ${list(result.bounds).length===4 && html`<small>网格范围（西、南、东、北） · ${result.bounds.map(n=>decimal(n,6)+'°').join('，')}</small>`}
    ${result.note&&html`<p>${result.note}</p>`}
    <div class="row">${entries(links).filter(([key])=>result.files?.[key]).map(([key,label])=>html`
      <button type="button" class="link" data-derived="${result.files[key]}">下载${label}</button>`)}</div>
    ${result.accepted_rows>0&&result.included_cells>0&&result.files?.mask&&result.files?.accepted?
      message('采用后将用保留记录和派生掩膜替换当前草稿中的输入引用。原始文件不变。请重新核查有效样本与分折。'):
      message('没有可用的掩膜或保留记录，不能采用。','warn')}`;
}

export function createArea(p,saved={}) {
  if (!p.observations || !p.layers.length) throw new Error('请先选择观测记录表与环境栅格。');
  return review(p,'area',{
    title:'设置可达区',button:'生成并核查',apply:'采用掩膜与保留记录',path:'areas',
    controls:html`<small>保留草图后可继续编辑，包括未闭合的顶点。保存工程版本后可跨会话恢复。关闭窗口会放弃此次修改。</small>
      ${saved.source?.observations && saved.source.observations!==p.observations && message('草图来源记录表已变化，请重新核对边界及分组。','warn')}
      <small>根据当前工程生成独立副本。选择方法后先计算可用面积，并核对保留和排除记录。</small>
      <div class="fields">
        <label>边界方法<select id="area-method" name="method">
          <option value="mcp">最小凸多边形（MCP）</option><option value="buffer">发生点缓冲区</option>
          <option value="bmcp">带缓冲的凸多边形</option><option value="bbox">矩形经纬范围</option>
          <option value="polygon">手绘或导入 GeoJSON</option></select></label>
        <div id="area-buffer" hidden>${num('buffer_km','缓冲距离（km）',50,0,20038)}</div>
      </div>
      <div class="fields" id="area-bounds" hidden>
        ${num('west','西界（°）','',-360,360)}${num('south','南界（°）','',-90,90)}
        ${num('east','东界（°）','',-360,360)}${num('north','北界（°）','',-90,90)}
      </div>
      <div id="area-groups" class="fields">
        <label>分组列（可选）<input name="group_by" placeholder="记录表中的列名"></label>
        <label>限定组名（可选）<input name="groups" placeholder="多个组名用逗号分隔"></label>
      </div>
      ${sketchMarkup()}`,
    bind(d,invalidate) {
      const sketch=initSketch(d,p,invalidate,saved);
      const method=$('#area-method',d);
      const toggle=(key,show)=>{
        const part=$(key,d);
        part.hidden=!show;
        part.querySelectorAll('input,select').forEach(el=>el.disabled=!show);
      };
      method.onchange=()=>{
        const mode=method.value;
        toggle('#area-buffer',['buffer','bmcp'].includes(mode));
        toggle('#area-bounds',mode==='bbox');
        toggle('#sketch',mode==='polygon');
        if (mode==='polygon') sketch.load();
      };
      if (['mcp','bmcp','buffer','bbox','polygon'].includes(saved.method)) method.value=saved.method;
      const names=['group_by','groups','buffer_km','west','south','east','north'];
      for (const name of names) {
        const field=$('[name='+name+']',d);
        if (saved.options?.[name]!=null) field.value=saved.options[name];
      }
      this.snapshot=()=>({
        method:method.value,source:{observations:p.observations,mask:p.mask,layers:p.layers.slice()},
        options:Object.fromEntries(names.map(k=>[k,$('[name='+k+']',d).value])),...sketch.snapshot()
      });
      method.onchange();
      return data=>{
        const method=data.get('method'),out={method};
        if (['buffer','bmcp'].includes(method)) {
          out.buffer_km=number(data,'buffer_km');
          if (out.buffer_km<=0) throw new Error('缓冲距离须大于 0。');
        }
        const by=data.get('group_by')?.trim(), groups=pieces(data.get('groups')||'');
        if (by) out.group_by=by;
        if (groups.length && !by) throw new Error('限定组名时请一并填写分组列。');
        if (groups.length) out.groups=groups;
        if (method==='bbox') {
          const bounds=['west','south','east','north'].map(k=>number(data,k));
          const [w,s,e,n]=bounds;
          if (s>=n || w===e || Math.abs(e-w)>360 || e-w===-360) throw new Error('请核对矩形范围。南界须低于北界，经度跨度须大于 0 且不超过 360°。');
          out.bounds=bounds;
        }
        if (method==='polygon') out.geojson=sketch.geometry();
        return out;
      };
    },
    render:areaSummary,
    patch:v=>v.accepted_rows>0&&v.included_cells>0&&v.files?.mask&&v.files?.accepted?
      {observations:v.files.accepted,mask:v.files.mask}:null
  });
}

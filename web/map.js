import {api, query, runPath} from './api.js';
import {$, html, option, toast} from './ui.js';
import {regionStats,zoneKinds} from './extras.js';

const climateLabels={
  mean:'预测均值',total_variance:'总方差',gcm_variance:'气候模式方差',
  sdm_variance:'单模型方差',interaction_variance:'交互项方差',
  gcm_share:'气候模式份额',sdm_share:'单模型份额',interaction_share:'交互项份额',zero_variance:'零方差标记'
};
function descriptionFor(name) {
  const parts=name.split('/').map(v=>v.trim());
  const stem=parts.at(-1).replace(/\.tiff?$/i,'');
  if (parts.includes('uncertainty') && Object.hasOwn(climateLabels,stem)) return climateLabels[stem];
  if (stem==='reference_weighted' || stem==='reference_committee') return '参考对照，仅供差异诊断';
  if (stem==='AOA') return '模型适用范围，0 为范围外，1 为范围内';
  if (stem==='DI') return '环境相异度指数';
  if (stem==='LPD') return '局部样本密度（记录数）';
  return '';
}
export function mapMarkup(layers) {
  if (!layers.length) return '';
  return html`<section class="panel stack" id="map">
    <div class="row split"><h2>地图</h2><small id="map-shape"></small></div>
    <div class="map-tools">
      <button class="utility" data-map="prev" ${layers.length<2 && 'disabled'}>上一层</button>
      <select id="layer" aria-label="选择图层">${layers.map((item,i)=>option(item.index,
        (i+1)+' / '+layers.length+'　'+item.name+(descriptionFor(item.name)?' · '+descriptionFor(item.name):''), layers[0].index))}</select>
      <button class="utility" data-map="next" ${layers.length<2 && 'disabled'}>下一层</button>
    </div>
    <div class="map-stage" tabindex="0" role="group" aria-label="地图操作区域" aria-describedby="map-help">
      <img alt="" draggable="false" hidden><span class="cross" hidden></span>
      <div class="map-loading" role="status">正在读取图层…</div>
    </div>
    <div class="map-toolbar"><div class="row">
        <button class="utility" data-map="minus" aria-label="缩小">−</button>
        <output id="map-zoom">1×</output>
        <button class="utility" data-map="plus" aria-label="放大">+</button>
        <button class="link" data-map="reset">复位</button>
        <button class="link" id="regions" data-map="regions" hidden>分区统计</button></div>
      <small id="legend"></small></div>
    <output id="probe" aria-live="polite">将指针移到地图上，或点按像元获取读数。</output>
    <details class="extra"><summary>操作说明</summary><p id="map-help">滚轮缩放，放大后拖动平移。地图获得焦点后用方向键取值，Shift 加方向键平移，+ 和 − 缩放，Home 复位。行列号从 1 开始。灰色表示无数据。连续图层的色标范围可能随视窗变化。</p></details>
  </section>`;
}

const clamp = (x,a,b) => Math.max(a, Math.min(b,x));
const center = (x,z) => clamp(x,0.5/z,1-0.5/z);
const emptyView = () => ({zoom:1,x:0.5,y:0.5});
const framePosition = (rect,frame) => {
  const scale = Math.min(rect.width/frame.width,rect.height/frame.height);
  const w=frame.width*scale, h=frame.height*scale;
  return {w,h,x:(rect.width-w)/2,y:(rect.height-h)/2};
};

export function mountMap(id, layers, uploadLimit) {
  const root = $('#map');
  if (!root) return () => {};
  const stage = $('.map-stage',root), image = $('img',root), picker = $('#layer',root);
  const marker = $('.cross',root), output = $('#probe',root), loading = $('.map-loading',root);
  const path = runPath(id,'/map?');
  const layerName=()=>layers[picker.selectedIndex]?.name?.split('/').at(-1)?.trim().replace(/\.tiff?$/i,'');
  const legend=$('#legend',root), regions=$('#regions',root);
  let view=emptyView(), params, frame, drag, cursor, disposed=false;
  let paintTimer, probeTimer, renderController, sampleController, revision=0;
  function cancelProbe() {
    clearTimeout(probeTimer);
    sampleController?.abort();
    marker.hidden=true;
    cursor=null;
  }
  function schedule(delay = 0) {
    const ticket = ++revision;
    clearTimeout(paintTimer);
    renderController?.abort();
    cancelProbe();
    frame=null;
    regions.hidden=true;
    drag=null;
    image.style.transform='';
    image.hidden=true;
    loading.hidden=false;
    loading.textContent='正在读取图层…';
    output.textContent='等待读取像元。';
    $('#map-shape',root).textContent='';
    legend.textContent='';
    legend.className='';
    $('#map-zoom',root).textContent=Number(view.zoom.toFixed(2))+'×';
    $('[data-map=minus]',root).disabled=view.zoom<=1;
    $('[data-map=plus]',root).disabled=view.zoom>=48;
    paintTimer=setTimeout(() => draw(ticket),delay);
  }
  async function draw(ticket) {
    const controller = renderController = new AbortController();
    const width=clamp(Math.round(stage.clientWidth*1.35),160,1200);
    const height=clamp(Math.round(stage.clientHeight*1.35),120,720);
    const spec = {layer:picker.value,width,height,...view};
    try {
      const next = await api(path+query(spec),{signal:controller.signal});
      if (disposed || ticket!==revision) return;
      if (!next.image?.startsWith('data:image/png;base64,') || !next.width || !next.height) throw new Error('地图数据格式无效。');
      const preload=new Image();
      preload.src=next.image;
      await preload.decode();
      if (disposed || ticket!==revision) return;
      params=spec;
      frame=next;
      regions.hidden=!zoneKinds.includes(frame.kind);
      image.src=next.image;
      image.alt=picker.selectedOptions[0]?.textContent || '当前图层';
      image.hidden=false;
      loading.hidden=true;
      $('#map-shape',root).textContent=next.cols+' × '+next.rows+' 像元';
      const isChange=['Change','OrdinalChange','NumericChange','UnknownChange'].includes(next.kind);
      legend.className=isChange?'change-key':next.kind==='Binary'?'binary-key':'scale-key';
      if (next.min==null && !isChange && next.kind!=='Binary') legend.className='';
      const description=descriptionFor(layers[picker.selectedIndex].name);
      legend.textContent=(description?description+'。':'')+(next.legend || '当前图层');
      output.textContent='悬停或点按取值，滚轮缩放，拖动平移。';
    } catch (error) {
      if (controller.signal.aborted || disposed || ticket!==revision) return;
      loading.textContent='读取失败。'+error.message+' 点击复位重试。';
      output.textContent='暂无可用读数。';
    }
  }
  function local(e) {
    if (!frame) return;
    const rect=stage.getBoundingClientRect(), a=framePosition(rect,frame);
    const u=(e.clientX-rect.left-a.x)/a.w, v=(e.clientY-rect.top-a.y)/a.h;
    if (u>=0 && v>=0 && u<1 && v<1) return {u,v,a};
  }
  function sample(u,v,delay=0) {
    if (!frame) return;
    const ticket=revision;
    const {width,height} = frame, a=framePosition(stage.getBoundingClientRect(),frame);
    const px=clamp(Math.floor(u*width),0,width-1),py=clamp(Math.floor(v*height),0,height-1);
    if (cursor?.px===px && cursor?.py===py) return;
    cancelProbe();
    cursor={px,py};
    marker.hidden=false;
    marker.style.left=(a.x+a.w*(px+0.5)/width)+'px';
    marker.style.top=(a.y+a.h*(py+0.5)/height)+'px';
    output.textContent='正在读取像元…';
    probeTimer=setTimeout(async () => {
      const controller=sampleController=new AbortController();
      try {
        const {probe:q}=await api(path+query({...params,px,py}),{signal:controller.signal});
        if (disposed || ticket!==revision || controller.signal.aborted) return;
        const label=q.label || (layerName()==='AOA' ? (q.value===1?'适用范围内':'适用范围外') : '');
        const value=q.value==null ? 'NoData（无数据）' : Number(q.value.toPrecision(8))+(label?' · '+label:'');
        output.textContent=`行 ${q.row+1}　列 ${q.col+1}　经度 ${q.lon.toFixed(6)}　纬度 ${q.lat.toFixed(6)}　值 ${value}`;
      } catch (error) {
        if (!controller.signal.aborted && ticket===revision && !disposed) {
          output.textContent='取值失败。'+error.message;
          cursor=null;
        }
      }
    },delay);
  }
  function zoom(f,u=0.5,v=0.5) {
    const old=view.zoom, next=clamp(old*f,1,48);
    if (next===old) return;
    const delta=1/old-1/next;
    view={zoom:next,x:center(view.x+(u-0.5)*delta,next),y:center(view.y+(v-0.5)*delta,next)};
    schedule(65);
  }
  function pan(dx,dy) {
    const {x,y,zoom:z}=view;
    view={zoom:z,x:center(x+dx/z,z),y:center(y+dy/z,z)};
    schedule(55);
  }
  function reset() { view=emptyView(); schedule(); }
  picker.onchange=reset;
  root.onclick=e=>{
    const action=e.target.closest('[data-map]')?.dataset.map;
    if (action==='regions' && frame && !regions.hidden) {
      regionStats(id,layers[picker.selectedIndex],uploadLimit).catch(error=>toast(error.message));
    } else if (action==='prev'||action==='next') {
      picker.selectedIndex=(picker.selectedIndex+(action==='next'?1:-1)+layers.length)%layers.length;
      reset();
    } else if (action==='reset') reset();
    else if (action==='plus'||action==='minus') zoom(action==='plus'?2:0.5);
  };
  stage.onwheel=e=>{
    const pos=local(e);
    if (!pos || !e.deltaY || e.ctrlKey || (e.deltaY>0 && view.zoom===1)) return;
    e.preventDefault();
    zoom(e.deltaY>0?1/1.4:1.4,pos.u,pos.v);
  };
  stage.onpointerdown=e=>{
    const pos=local(e);
    if (!pos || e.button!==0) return;
    drag={x:e.clientX,y:e.clientY,id:e.pointerId,a:pos.a};
    stage.setPointerCapture(e.pointerId);
  };
  stage.onpointermove=e=>{
    if (drag && drag.id===e.pointerId && view.zoom>1) {
      cancelProbe();
      image.style.transform=`translate(${e.clientX-drag.x}px, ${e.clientY-drag.y}px)`;
    } else if (!drag && e.pointerType==='mouse') {
      const pos=local(e);
      if (pos) sample(pos.u,pos.v,170);
      else if (cursor) { cancelProbe();output.textContent='指针位于栅格范围外。'; }
    }
  };
  stage.onpointercancel=()=>{drag=null;image.style.transform='';};
  stage.onpointerup=e=>{
    if (!drag || drag.id!==e.pointerId) return;
    const {x,y,a}=drag;
    stage.onpointercancel();
    if (view.zoom>1 && Math.hypot(e.clientX-x,e.clientY-y)>4) return pan((x-e.clientX)/a.w,(y-e.clientY)/a.h);
    const pos=local(e);
    if (pos) sample(pos.u,pos.v);
  };
  stage.onkeydown=e=>{
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    const deltas={ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1]};
    if (['+','='].includes(e.key)) zoom(2);
    else if (e.key==='-') zoom(0.5);
    else if (e.key==='Home') reset();
    else if (Object.hasOwn(deltas,e.key) && frame) {
      const [dx,dy]=deltas[e.key];
      if (e.shiftKey) pan(dx*0.15,dy*0.15);
      else sample(((cursor?.px ?? Math.floor(frame.width/2))+dx+0.5)/frame.width,
        ((cursor?.py ?? Math.floor(frame.height/2))+dy+0.5)/frame.height);
    } else return;
    e.preventDefault();
  };
  const observer=new ResizeObserver(()=>schedule(90));
  observer.observe(stage);
  return () => {
    disposed=true;
    observer.disconnect();
    clearTimeout(paintTimer);
    cancelProbe();
    renderController?.abort();
  };
}

import {api,saveBlob} from './api.js';
import {$,html,paint,option,fmt} from './ui.js';

export const sketchMarkup=()=>html`<div id="sketch" class="stack" hidden>
  <div class="row split"><h3>绘制可达区</h3><div class="row">
    <label class="button utility" for="shape-file">导入 GeoJSON</label>
    <input type="file" id="shape-file" class="sr" accept=".geojson,.json,application/geo+json">
    <button type="button" class="link" id="shape-export">导出多边形</button>
  </div></div>
  <small>单击底图添加顶点，拖动圆点可更改位置。也可在下方输入经纬度。每条环至少需要 3 个不同顶点，提交时自动闭合。</small>
  <div id="landscape" hidden>
    <img alt="服务器环境栅格及发生点" draggable="false">
    <svg id="draw-map" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 850 480" preserveAspectRatio="none"
      role="img" aria-label="可达区编辑底图。可使用下方数值控件编辑顶点。">
      <g id="sample-layer"></g><g id="polygon-layer"></g><g id="handles"></g>
    </svg>
  </div>
  <div class="row split"><small id="landscape-status" role="status"></small>
    <button hidden type="button" class="link" id="landscape-retry">重试读取底图</button></div>
  <div class="fields">
    <label>编辑的边界<select id="shape-ring"></select></label>
    <label>当前顶点<select id="shape-vertex"></select></label>
    <label>经度（°）<input type="number" id="shape-lon" step="any"></label>
    <label>纬度（°）<input type="number" id="shape-lat" step="any"></label>
  </div>
  <div class="row">
    <button type="button" class="utility" id="shape-add">添加顶点</button>
    <button type="button" class="utility" id="shape-change">更新选中点</button>
    <button type="button" class="link danger" id="shape-delete">删除选中点</button>
    <button type="button" class="link" id="shape-undo">撤销</button>
    <button type="button" class="link" id="shape-clear">清空</button>
  </div>
  <small>支持 Polygon、MultiPolygon 和多边形要素集，保留孔洞。只读取和导出几何，不保留要素属性。坐标使用 EPSG:4326，跨日界线可使用连续经度。</small>
  <div role="alert" class="inline-error" id="shape-error"></div>
</div>`;

const finite=n=>typeof n==='number' && Number.isFinite(n);
const same=(a,b)=>a[0]===b[0]&&a[1]===b[1];
const valid=pair=>Array.isArray(pair)&&pair.length>=2&&pair.length<=3&&finite(pair[0])&&finite(pair[1])&&Math.abs(pair[0])<=360&&Math.abs(pair[1])<=90;
function limits(polys) {
  if (polys.length>128 || polys.some(poly=>poly.length>128) ||
    polys.flat().reduce((sum,ring)=>sum+ring.length+1,0)>4096) {
    throw new Error('最多 128 个面，每个面不超过 128 条环。全部顶点含闭合点不能超过 4096 个。');
  }
}
const copy=value=>JSON.parse(JSON.stringify(value));
function unpack(value) {
  const groups=[];
  function collect(v) {
    if (v?.crs && !['EPSG:4326','urn:ogc:def:crs:OGC:1.3:CRS84','urn:ogc:def:crs:EPSG::4326'].includes(v.crs.properties?.name)) {
      throw new Error('GeoJSON 坐标系需为 WGS84 经纬度。请转换后再导入。');
    }
    if (v?.type==='FeatureCollection' && Array.isArray(v.features)) return v.features.forEach(collect);
    if (v?.type==='Feature') return collect(v.geometry);
    if (v?.type==='MultiPolygon' && Array.isArray(v.coordinates)) return v.coordinates.forEach(vertices=>collect({type:'Polygon',coordinates:vertices}));
    if (v?.type!=='Polygon'||!Array.isArray(v.coordinates)||!v.coordinates.length) throw new Error('需要 GeoJSON 多边形，不能使用点或线。');
    groups.push(v.coordinates.map(ring=>{
      if (!Array.isArray(ring)||ring.length<4||!ring.every(valid)||!same(ring[0],ring.at(-1))) throw new Error('每条边界应为闭合的经纬度坐标序列。');
      return ring.slice(0,-1).map(([x,y])=>[x,y]);
    }));
  }
  collect(value);
  if (!groups.length) throw new Error('未找到多边形。');
  limits(groups);
  return groups;
}
function geometry(polygons) {
  limits(polygons);
  const closed=polygons.map(p=>p.map(ring=>{
    if (ring.length<3 || new Set(ring.map(point=>point.join(','))).size<3) throw new Error('每条边界至少需要 3 个不同顶点。');
    return [...ring,ring[0]];
  }));
  return closed.length===1?{type:'Polygon',coordinates:closed[0]}:{type:'MultiPolygon',coordinates:closed};
}

export function initSketch(d,project,invalidate,saved={}) {
  const el=id=>$('#'+id,d), map=el('draw-map'), root=el('landscape');
  const controller=new AbortController(), undo=[];
  let polygons=[[[]]], ringNo=0, selected=-1, drag=null, meta, loading=false;
  try {
    if (saved.geojson) polygons=unpack(saved.geojson);
    else if (Array.isArray(saved.vertices) && saved.vertices.length &&
      saved.vertices.every(poly=>Array.isArray(poly)&&poly.length&&poly.every(r=>Array.isArray(r)&&r.every(valid)))) {
      limits(saved.vertices);
      polygons=copy(saved.vertices);
    }
    selected=polygons[0][0].length-1;
  } catch(e) { el('shape-error').textContent='无法恢复原边界。'+e.message; }
  const rings=()=>polygons.flat();
  const current=()=>rings()[ringNo];
  const error=message=>el('shape-error').textContent=message;
  const remember=()=>{
    if (undo.length>=25) undo.shift();
    undo.push({polygons:copy(polygons),ringNo,selected});
    invalidate();
    error('');
  };
  function xy([lon,lat]) {
    const {west,east,north,south}=meta;
    const adjusted=Math.abs(lon-west)<1e-8?west:Math.abs(lon-east)<1e-8?east:west+((lon-west)%360+360)%360;
    return [(adjusted-west)*850/(east-west),(north-lat)*480/(north-south)];
  }
  function lonlat(event) {
    const bounds=map.getBoundingClientRect();
    const clamp=v=>Math.min(1,Math.max(0,v));
    const u=clamp((event.clientX-bounds.left)/bounds.width),v=clamp((event.clientY-bounds.top)/bounds.height);
    const x=meta.west+u*(meta.east-meta.west);
    return [Math.abs(x)>360?((x+180)%360+360)%360-180:x,meta.north-v*(meta.north-meta.south)].map(v=>Number(v.toFixed(9)));
  }
  function paintShape() {
    if (!meta) return;
    const paths=polygons.map(poly=>poly.map(ring=>ring.length?'M'+ring.map(pt=>xy(pt).join(',')).join(' L')+(ring.length>=3?' Z':''):'').join(' '));
    paint(el('polygon-layer'),paths.map(path=>html`<path d="${path}" fill-rule="evenodd"/>`));
    paint(el('handles'),current().map((pt,i)=>{
      const [x,y]=xy(pt);
      return html`<circle cx="${x}" cy="${y}" r="${selected===i?8:6}" data-vertex="${i}" class="${selected===i?'selected':''}"/>`;
    }));
  }

  function redraw() {
    const options=polygons.flatMap((poly,i)=>poly.map((_,j)=>'多边形 '+(i+1)+(j?' · 孔洞 '+j:' · 外边界')));
    paint(el('shape-ring'),options.map((text,i)=>option(i,text,ringNo)));
    paint(el('shape-vertex'),current().length?
      current().map((pt,i)=>option(i,(i+1)+' · '+pt.map(n=>n.toFixed(5)).join(', '),selected)):option('','尚无顶点',''));
    const point=current()[selected];
    el('shape-change').disabled=el('shape-delete').disabled=!point;
    el('shape-lon').value=point?.[0]??'';
    el('shape-lat').value=point?.[1]??'';
    el('shape-undo').disabled=!undo.length;
    el('shape-clear').disabled=!rings().some(r=>r.length);
    paintShape();
  }
  el('shape-ring').onchange=e=>{
    ringNo=Number(e.target.value);
    selected=current().length?0:-1;
    redraw();
  };
  el('shape-vertex').onchange=e=>{selected=Number(e.target.value);redraw();};
  function insert(point,replace=false) {
    if (!valid(point)) return error('请输入有效经纬度。纬度范围为 −90 至 90。');
    if (!replace && rings().reduce((sum,r)=>sum+r.length+1,0)>=4096) return error('已达到含闭合点 4096 个顶点的上限。');
    if (!replace && current().length && same(current().at(-1),point)) return error('请勿连续添加相同顶点。');
    remember();
    if (replace) current()[selected]=point;
    else selected=current().push(point)-1;
    redraw();
  }
  const pair=()=>[el('shape-lon').valueAsNumber,el('shape-lat').valueAsNumber];
  el('shape-add').onclick=()=>insert(pair());
  el('shape-change').onclick=()=>insert(pair(),true);
  el('shape-delete').onclick=()=>{
    if (selected<0) return;
    remember();
    current().splice(selected,1);
    selected=Math.min(selected,current().length-1);
    redraw();
  };
  el('shape-undo').onclick=()=>{
    if (!undo.length) return;
    ({polygons,ringNo,selected}=undo.pop());
    error('');
    invalidate();
    redraw();
  };
  el('shape-clear').onclick=()=>{remember();polygons=[[[]]];ringNo=0;selected=-1;redraw();};
  el('shape-export').onclick=()=>{
    try {
      saveBlob('Sdmflow-area.geojson',[JSON.stringify(geometry(polygons),null,2)],'application/geo+json');
    } catch(e) {error(e.message);}
  };
  el('shape-file').onchange=async e=>{
    const file=e.target.files[0];
    if (!file) return;
    try {
      const input=unpack(JSON.parse((await file.text()).replace(/^\uFEFF/,'')));
      if (!d.open) return;
      remember();
      polygons=input;
      ringNo=0;
      selected=0;
      redraw();
    } catch(ex) {error(ex.message);}
    finally {e.target.value='';}
  };
  map.onpointerdown=e=>{
    if (e.button!==0 || drag || !meta) return;
    const vertex=e.target.dataset.vertex;
    map.setPointerCapture(e.pointerId);
    drag={id:e.pointerId,pos:[e.clientX,e.clientY],vertex:vertex==null?-1:Number(vertex),moved:false};
    if (vertex!=null) {selected=Number(vertex);redraw();}
  };
  map.onpointermove=e=>{
    if (!drag || drag.id!==e.pointerId || drag.vertex<0) return;
    if (!drag.moved) {
      if (Math.hypot(e.clientX-drag.pos[0],e.clientY-drag.pos[1])<2) return;
      remember();
      drag.moved=true;
    }
    current()[drag.vertex]=lonlat(e);
    paintShape();
  };
  map.onpointerup=e=>{
    if (drag?.id!==e.pointerId) return;
    if (drag.vertex<0) insert(lonlat(e));
    else redraw();
    drag=null;
  };
  map.onpointercancel=()=>{drag=null;redraw();};
  async function load() {
    if (loading || meta || !d.open) return;
    loading=true;
    el('landscape-retry').hidden=true;
    el('landscape-status').textContent='正在读取环境底图与发生点…';
    try {
      const value=await api('landscape',{method:'POST',json:{project,width:850,height:480},signal:controller.signal});
      if (!d.open) return;
      if (!value.image?.startsWith('data:image/png;base64,') || !(value.north>value.south && value.east>value.west)) {
        throw new Error('底图或经纬范围无效。');
      }
      const image=$('img',root);
      image.src=value.image;
      await image.decode();
      if (!d.open) return;
      meta=value;
      root.hidden=false;
      const points=(value.points||[]).filter(valid);
      paint(el('sample-layer'),points.map(pt=>{
        const [x,y]=xy(pt);
        return html`<circle cx="${x}" cy="${y}" r="2.4"/>`;
      }));
      const scale=value.min==null?'当前窗口无有效像元':'浅黄至深绿 '+value.min.toPrecision(5)+' 至 '+value.max.toPrecision(5);
      const locations=value.marker_status==='unordered_response'?'无序分类不推断发生点':'发生点显示 '+fmt(points.length)+' / '+fmt(value.count);
      el('landscape-status').textContent=(value.variable||'环境底图')+' · '+scale+' · 灰色为无数据 · '+locations+
        ' · 经度 '+value.west.toFixed(3)+' 至 '+value.east.toFixed(3)+'°　纬度 '+value.south.toFixed(3)+' 至 '+value.north.toFixed(3)+'°';
      redraw();
    } catch(e) {
      if (!controller.signal.aborted) {
        el('landscape-status').textContent='底图未载入。'+e.message+' 仍可用经纬度编辑。';
        el('landscape-retry').hidden=false;
      }
    } finally {loading=false;}
  }
  el('landscape-retry').onclick=load;
  d.addEventListener('close',()=>controller.abort(),{once:true});
  redraw();
  return {load,geometry:()=>geometry(polygons),snapshot:()=>{
    if (!rings().some(r=>r.length)) return {};
    try {return {geojson:geometry(polygons)};}
    catch {return {vertices:copy(polygons)};}
  }};
}

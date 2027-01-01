import {api,download,query,runPath,segment} from './api.js';
import {$,html,icon,paint,dialog,fmt,bytes,shortId,stateText,list,message} from './ui.js';

export function workflow(s) {
  const p=s.project,editor=s.editor || {},record=editor.stages || {};
  const find=k=>s.runs.find(r=>r.id===record[k]);
  const ready=Boolean(p.observations && (p.layers.length||p.table_columns.length));
  const stale=k=>list(editor.stale).includes(k);
  const status=k=>stale(k)?'已更改':stateText[find(k)?.status] || '待执行';
  const page=(id,title)=>html`<button class="link" data-page="${id}">${title} ${icon('next')}</button>`;
  const action=(key,title,id='')=>html`<button class="link" data-act="${key}" data-id="${id}">${title}</button>`;
  const outputs=key=>{
    const r=find(key);
    return r && html`${action('run','查看 '+shortId(r.id),r.id)}
      ${r.status==='completed' && action('stages','导出阶段 ZIP',r.id)}`;
  };
  const mapKey=['train','project','assemble'].map(find).filter(Boolean).sort((a,b)=>b.created-a.created)[0]?.kind || 'train';
  const candidateRun=[find('validate'),find('train')].filter(r=>r?.status==='completed').sort((a,b)=>b.created-a.created)[0];
  const rows=[
    ['工程数据',ready?'已配置':'待导入', '检查物种、响应类型、变量单位与网格。',page('data','编辑数据')],
    ['地理编辑与可达区',s.areaUndo?'已采用':editor.method?'已有草图':p.mask?'已有掩膜':'可选',
      'Wallace 式区域编辑。按记录生成或在实际环境图层上绘制，预览后再采用。',
      [!s.table && ready?action('area-open','编辑区域'):page('data','选择栅格'),s.areaUndo&&action('area-undo','撤销采用'),
       String(p.mask||'').startsWith('derived/') && action('area-archive','下载区域 ZIP')]],
    ['采样与变量核查',s.checked===false?'分折需修正':s.checked===true?'核查通过':status('prepare'),
      '按 flexsdm 的环境分箱思路稀疏化发生点。检查训练折的相关性和 VIF。',[page('sampling','编辑采样'),outputs('prepare')]],
    ['空间验证',status('validate'),'按 blockCV 的思路选择分组、网格或验证缓冲，查看折外表现。',
      [action('workflow-validation','配置仅验证'),outputs('validate')]],
    ['候选优选',editor.shortlist?.ids?.length?'已标记 '+editor.shortlist.ids.length+' 项':candidateRun?'可查看':'待评估',
      'SDMtune 式折内搜索与 ENMeval 式 MAXNET 多指标优选。候选评分不代替独立验证。',
      [page('models','设置网格'),html`<button class="link" id="candidate-open" data-act="candidates"
        data-id="${editor.shortlist?.run_id || candidateRun?.id || ''}">管理候选</button>`]],
    ['ENMeval 独立评估',status('enmeval'),'与当前工程共用数据，独立配置空间分区、候选比较和零模型检验。此项可选。',[page('enmeval','设置 ENMeval'),outputs('enmeval')]],
    ['训练与制图',status(mapKey),'核对单模型与集合规则，投影到不同情景，查看地图、面积与变化。',
      [action('workflow-train','配置训练'),page('projection','编辑投影'),outputs(mapKey)]]
  ];
  return html`<section class="panel stack" id="workflow-panel">
    <div class="row split"><h2>${s.name}</h2>${page('history','全部任务')}</div>
    <small>步骤与输出跟随当前草稿。保存版本可保留地图草图、运行索引与候选标记。已更改的步骤只提供历史结果。</small>
    <ol class="workflow-list">${rows.map(([title,state,body,controls],i)=>html`<li>
      <span class="workflow-index">${i+1}</span><div><div class="row split"><h3>${title}</h3>
        <span class="badge">${state}</span></div><small>${body}</small><div class="row">${controls}</div></div>
    </li>`)}</ol>
    <small>上述名称标明方法与交互参考。实际任务由当前服务器的 Rust 引擎执行。</small></section>`;
}

export function stageArchive(id) {
  const d=dialog('按阶段导出',html`<small>当前运行 ${shortId(id)}。ZIP 可能含观测坐标和拟合参数，分享前请检查数据授权。</small>
    <div class="stack" id="stage-list" role="status">正在读取可用阶段…</div>`,'关闭',true);
  $('footer [data-dismiss]',d).hidden=true;
  const target=$('#stage-list',d), controller=new AbortController();
  d.onclose=()=>controller.abort();
  api(runPath(id,'/stages'),{signal:controller.signal}).then(data=>{
    const rows=list(data.stages);
    paint(target,rows.length?rows.map((stage,i)=>html`<div class="row split">
      <div><b>${stage.name}</b><small>${fmt(stage.files)} 个文件 ${stage.bytes!=null?' · '+bytes(stage.bytes):''}</small></div>
      <button class="utility" type="button" data-stage="${i}">${icon('download')} 下载 ZIP</button></div>`):'没有可导出的阶段。');
    target.onclick=async event=>{
      const button=event.target.closest('[data-stage]');
      if (!button) return;
      const stage=rows[button.dataset.stage];
      button.disabled=true;
      try {
        await download(runPath(id,'/stages/'+segment(stage.id)),'Sdmflow-'+id+'-'+stage.id+'.zip',stage.bytes);
      } catch(error) {$('.inline-error',d).textContent=error.message;}
      finally {button.disabled=false;}
    };
  }).catch(error=>{if (d.open) paint(target,message(error.message,'bad'));});
}
export const areaArchive=path=>download('derived/archive?'+query({path}),'Sdmflow-area.zip');

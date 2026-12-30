import {html,message,entries,list,ask,tabular} from './ui.js';

const selected=(p,model)=>p.models.includes(model);
export const glmnet=p=>p.parameters.maxnet_solver==='glmnet';
export const nnet=p=>p.parameters.ann_optimizer==='nnet';
export const fixedDnn=p=>['cito_default','cito_lower','cito_matched'].includes(p.dnn_recipe);
const binary=p=>['presence','binary'].includes(p.response);

export function inactiveAxis(p,model,key) {
  return model==='MAXNET' && glmnet(p) && key==='maxnet_iterations'
    || model==='ANN' && nnet(p) && ['learning_rate','batch'].includes(key)
    || model==='DNN' && fixedDnn(p);
}
export function solverConflict(p) {
  if (selected(p,'MAXNET') && glmnet(p)) {
    if (p.categorical.length) return 'MAXNET 参考路径仅接受连续预测变量。请核对工程数据或改用原生求解器。';
    if (p.weights!=='uniform' || p.prevalence!=null) return 'MAXNET 参考路径需要等权样本。请在采样与分折页选择等权并清空目标出现比例。';
  }
  if (selected(p,'DNN') && p.dnn_recipe==='cito_matched' && !binary(p)) return 'cito 对照仅适用于出现点与背景或实测有无。';
  if (p.tune) {
    if (p.models.length===1 && selected(p,'DNN') && fixedDnn(p)) return '固定 DNN 不使用调参，请取消勾选调参后再运行。';
    const keys=entries(p.search).flatMap(([name,spec])=>Object.keys(spec.axes).filter(k=>inactiveAxis(p,name,k)).map(k=>name+'.'+k));
    if (fixedDnn(p) && p.grid?.DNN) keys.push('grid.DNN');
    if (keys.length) return '当前求解器不支持这些调参轴，原网格已保留。请调整网格或关闭调参。'+keys.join('、');
  }
  return '';
}
export function solverNotes(p) {
  const conflict=solverConflict(p);
  const models=p.models.filter(m=>['ANN','MAXNET','DNN'].includes(m));
  if (!models.length) return '';
  return html`
    ${conflict && message(conflict,'warn')}
    <div class="row split"><small>数值对照 · ${models.join('、')}</small>
      <button id="package-reference" type="button" class="utility" data-act="package-reference">R 包对照…</button>
    </div>`;
}

export async function referencePreset(p) {
  const names=p.models.filter(k=>['MAXNET','ANN','DNN'].includes(k));
  if (!names.length) return null;
  if (names.includes('DNN')&&!binary(p)) throw new Error('cito 对照只支持二元响应。');
  if (names.includes('MAXNET')&&p.categorical.length) throw new Error('MAXNET 参考路径要求全部预测变量为连续型。');
  const params={...p.parameters}, changes={weights:'uniform',prevalence:null,reference_options:true,tune:false};
  const lines=[];
  if (p.bigboss_options) { changes.bigboss_options=false;lines.push('关闭旧版 Bigboss 预设。'); }
  if (names.includes('MAXNET')) {
    Object.assign(params,{maxnet_solver:'glmnet',maxnet_penalty:1,maxnet_features:'auto'});
    lines.push('MAXNET 使用 glmnet 路径、正则乘数 1 和自动特征。原生迭代上限与重启值保留但暂停使用。');
  }
  if (names.includes('ANN')) {
    Object.assign(params,{ann_optimizer:'nnet',ann_units:6,decay:0.05,epochs:300});
    lines.push('ANN 使用 nnet 全批 BFGS，隐藏单元 6，衰减 0.05，最多 300 步。');
  }
  if (names.includes('DNN')) {
    changes.dnn_recipe='cito_matched';
    lines.push('DNN 使用 cito 对照，固定 16/8 层宽、tanh、Adam、80 轮、批量 32 和样本标准差。');
  }
  const yes=await ask('将 R 包对照设置应用到草稿？',html`
    <p>仅修改当前草稿，仍由 Rust 执行。请在确认后自行保存或训练。</p>
    ${message('以下全局设置影响所选全部算法（'+p.models.join('、')+'）。改为等权，清空目标出现比例，开启参考参数并关闭调参。原候选网格保留在草稿。','warn')}
    ${lines.map(line=>html`<p>${line}</p>`)}`,'确认应用');
  return yes?{...changes,parameters:params}:null;
}

function fits(metrics,name) {
  const model=metrics?.[name] || {};
  const rows=list(model.folds).map((v,i)=>({name:'第 '+(v.fold ?? i+1)+' 折',record:v}));
  if (model.nnet || model.convergence || model.effective_settings) rows.push({name:'全量',record:model});
  return rows;
}
export const hasGlmnet=metrics=>fits(metrics,'MAXNET').some(({record:r})=>
  r.convergence?.solver==='glmnet' || r.convergence?.criterion==='relative_binomial_deviance_step' ||
  r.effective_settings?.parameters?.maxnet_solver==='glmnet');

export function solverReport(metrics) {
  const ann=fits(metrics,'ANN').filter(v=>v.record.nnet);
  const max=fits(metrics,'MAXNET').filter(v=>v.record.convergence);
  const useGlmnet=hasGlmnet(metrics);
  const cito=fits(metrics,'DNN').some(v=>v.record.effective_settings?.strategy==='cito_matched');
  if (!ann.length && !useGlmnet && !cito) return '';
  const failed=ann.filter(v=>v.record.nnet.converged===false);
  const state=flag=>flag===true?'已收敛':flag===false?'未达停止条件':'未记录';
  return html`<section class="panel stack" id="solver-report">
    <h2>求解器与停止条件</h2>
    ${failed.length>0 && message('ANN · nnet 有 '+failed.length+' 项拟合未达停止条件。请核对相应折和迭代上限。','warn')}
    ${ann.length>0 && html`<details class="extra" ${failed.length>0&&'open'}>
      <summary>ANN · nnet 全批 BFGS，${ann.length} 项拟合</summary>
      ${tabular(['分区','实际步数','步数上限','状态'],ann.map(({name,record:{nnet:r}})=>
        [name,r.steps,r.limit,state(r.converged)]))}
    </details>`}
    ${useGlmnet && html`<small>MAXNET 使用 glmnet 参考路径。停止判据为相对二项偏差步长。下表中的迭代次数表示坐标扫描次数。</small>
      <details class="extra"><summary>MAXNET · glmnet 运行记录</summary>
        ${tabular(['分区','路径级数','扫描次数','扫描上限','判据','状态'],max.map(({name,record:{convergence:r}})=>
          [name,r.path_levels,r.iterations,r.limit,r.tolerance,state(r.converged)]))}
      </details>`}
    ${cito && html`<small>DNN 采用 cito 固定对照配方，16/8 层宽，tanh、Adam、80 轮、批量 32，按样本标准差标准化。</small>`}
  </section>`;
}

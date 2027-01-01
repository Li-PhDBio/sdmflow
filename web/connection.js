import {api} from './api.js';
import {$,html,icon} from './ui.js';

const portNumber=n=>Number.isInteger(n) && n>=1 && n<=65535;
const readPort=text=>/^[0-9]+$/.test(text) && portNumber(Number(text)) ? Number(text) : null;
const box=(id,label)=>html`<label for="${id}">${label}
  <input type="text" inputmode="numeric" autocomplete="off" spellcheck="false" id="${id}"
    aria-describedby="port-format connection-status" disabled>
</label>`;

export function connectionFields() {
  const browserPort=location.port || (location.protocol==='https:'?'443':'80');
  return html`<section class="port-settings" aria-labelledby="connection-title">
    <div class="row split"><h3 id="connection-title">连接与端口</h3>
      <button class="link" type="button" id="connection-retry">${icon('refresh')} 刷新</button></div>
    <dl id="connection-current" class="port-facts">
      <div><dt>浏览器当前连接</dt><dd id="connection-browser">${location.hostname}:${browserPort}</dd></div>
      <div><dt>服务器映射</dt><dd id="current-host-port">正在读取…</dd></div>
      <div><dt>容器内监听</dt><dd id="current-listen-port">正在读取…</dd></div>
    </dl>
    <small id="connection-instance"></small>
    <div class="fields" id="port-fields">
      ${box('host-port','服务器访问端口（Docker 映射）')}
      ${box('listen-port','容器内监听端口')}
    </div>
    <small id="port-format">请输入 1 至 65535 的十进制整数。新部署只指定 --port 时内外端口相同，可用 --listen-port 单独设置容器端口。</small>
    <div class="row split">
      <small id="connection-jobs"></small>
      <button class="utility" type="button" id="connection-plan" disabled>生成变更命令</button>
    </div>
    <small id="connection-status" role="status" aria-live="polite" aria-atomic="true">正在读取连接信息…</small>
    <div id="connection-output" hidden>
      <div class="row split"><label for="connection-command">部署命令</label>
        <button type="button" id="copy-command" class="link" disabled>复制命令</button></div>
      <textarea readonly rows="2" spellcheck="false" id="connection-command" aria-describedby="connection-guide-text"></textarea>
    </div>
    <div id="connection-manual" hidden>
      <small>实例未托管。请管理员沿用原数据卷、挂载和权限手工重建。下面仅为配置片段，示例将服务器本机的 18090 映射到容器的 8090。</small>
      <code>-p 127.0.0.1:18090:8090 -e SDMFLOW_PORT=8090</code>
    </div>
    <small id="connection-guide-text">端口建议仅在此窗口有效，点“确定”不会更改端口。请先保存草稿。管理员在部署目录执行重建命令后，当前连接将中断。</small>
    <small>托管实例切换端口时先暂停旧容器。新容器通过健康检查后才接受写入，检查失败则恢复旧容器。</small>
    <details id="connection-guidance" class="extra"><summary>通过 SSH 转发时如何连接？</summary>
      <p>浏览器端口可以与服务器端口不同。重建后，请将已有 SSH 隧道的目标改成服务器的新访问端口，本地端口可以保持原值。使用服务器回环映射时，目标地址为 127.0.0.1。使用反向代理时请同步修改上游地址。</p>
    </details>
  </section>`;
}

export function bindConnection(d) {
  d.classList.add('settings-dialog');
  const el=id=>$('#'+id,d);
  const host=el('host-port'), listen=el('listen-port'), retry=el('connection-retry');
  const plan=el('connection-plan'), output=el('connection-output'), command=el('connection-command');
  const copy=el('copy-command'), status=el('connection-status'), jobs=el('connection-jobs');
  let current, request, accepted;
  const notify=(text,kind='')=>{
    status.textContent=text;
    status.dataset.kind=kind;
  };
  function reset() {
    request?.abort();
    request=null;
    accepted=null;
    command.value='';
    copy.disabled=true;
    output.hidden=true;
  }
  function busy() {return current?.active_jobs>0;}
  function buttons() {
    plan.disabled=!current?.managed || !!request || busy();
    const disabled=!current?.managed || retry.disabled;
    host.disabled=listen.disabled=disabled;
  }
  function describe(value) {
    if (typeof value?.managed!=='boolean' || !portNumber(value.listen_port) ||
        (value.managed && !portNumber(value.host_port)) || !Number.isInteger(value.active_jobs) || value.active_jobs<0) {
      throw new Error('服务器返回的连接信息不完整，请刷新后重试。');
    }
    current=value;
    el('current-host-port').textContent=portNumber(value.host_port)?value.host_port:'未提供';
    el('current-listen-port').textContent=value.listen_port;
    const scope=value.loopback_only==null?'映射范围未知':value.loopback_only?'仅映射到服务器回环地址':'映射包含非回环地址';
    el('connection-instance').textContent=[value.instance,scope,'浏览器可能经 SSH 转发或代理连接'].filter(Boolean).join(' · ');
    jobs.textContent=value.active_jobs?'运行或排队中 · '+value.active_jobs+' 项':'当前无运行或排队任务';
    el('connection-manual').hidden=value.managed;
    el('port-fields').hidden=el('port-format').hidden=!value.managed;
  }

  function values(focus=false) {
    const h=readPort(host.value), l=readPort(listen.value);
    host.setAttribute('aria-invalid',String(h===null));
    listen.setAttribute('aria-invalid',String(l===null));
    if (h===null || l===null) {
      const invalid=h===null?host:listen;
      notify((h===null?'服务器访问端口':'容器内监听端口')+'须为 1 至 65535 的整数，请只输入数字。','error');
      if (focus) invalid.focus();
      return null;
    }
    return {host_port:h,listen_port:l};
  }
  function hint(stale=false) {
    if (!current?.managed) return notify('当前实例未托管，无法生成变更命令。','warning');
    if (busy()) return notify('有任务正在运行或排队，请在任务结束后刷新。','warning');
    const fields=values();
    if (!fields) return;
    if (stale) return notify('端口已修改，旧命令已失效。请重新生成。');
    if (fields.host_port===current.host_port && fields.listen_port===current.listen_port) {
      notify('端口未变化，无需重建。');
    } else notify('可生成变更命令，不会在此页面执行。');
  }
  async function load() {
    const keepHost=current?.managed && readPort(host.value)!==current.host_port;
    const keepListen=current?.managed && readPort(listen.value)!==current.listen_port;
    reset();
    const ctrl=request=new AbortController();
    retry.disabled=true;
    buttons();
    notify('正在读取连接信息…');
    try {
      const data=await api('connection',{signal:ctrl.signal});
      if (!d.open || request!==ctrl) return;
      describe(data);
      if (!keepHost) host.value=data.host_port??'';
      if (!keepListen) listen.value=data.listen_port;
      hint();
    } catch(error) {
      if (ctrl.signal.aborted || !d.open) return;
      current=null;
      el('current-host-port').textContent=el('current-listen-port').textContent='未读取';
      el('connection-instance').textContent=jobs.textContent='';
      el('connection-manual').hidden=el('port-fields').hidden=el('port-format').hidden=true;
      notify('读取连接信息失败。'+error.message+' 请刷新重试。','error');
    } finally {
      if (request===ctrl) {request=null;retry.disabled=false;buttons();}
    }
  }
  async function generate() {
    if (!current?.managed || busy() || request) return;
    reset();
    const ports=values(true);
    if (!ports) return;
    if (ports.host_port===current.host_port && ports.listen_port===current.listen_port) {
      return notify('端口未变化，无需重建。');
    }
    const ctrl=request=new AbortController();
    buttons();
    notify('正在核对端口与任务状态…');
    try {
      const data=await api('connection/plan',{method:'POST',json:ports,signal:ctrl.signal});
      if (!d.open || request!==ctrl) return;
      describe(data);
      if (!current.managed || busy()) return hint();
      if (ports.host_port!==readPort(host.value) || ports.listen_port!==readPort(listen.value)) return hint(true);
      if (!data.changed || (ports.host_port===data.host_port && ports.listen_port===data.listen_port)) {
        return notify('端口未变化，无需重建。');
      }
      if (data.new_host_port!==ports.host_port || data.new_listen_port!==ports.listen_port ||
          typeof data.command!=='string' || !data.command.trim()) {
        throw new Error('未收到与当前端口一致的命令，请刷新重试。');
      }
      accepted={...ports,command:data.command};
      command.value=data.command;
      output.hidden=false;
      copy.disabled=false;
      notify('已生成命令，尚未执行。请确认服务器端口可用并已获分配。','ready');
      output.scrollIntoView({block:'nearest'});
    } catch(error) {
      if (ctrl.signal.aborted || !d.open) return;
      // A concurrent port change and a busy queue both return HTTP 409.
      if (error.status===409) return load();
      notify(error.message+' 请刷新后重试。','error');
    } finally {
      if (request===ctrl) {request=null;buttons();}
    }
  }
  function edit() {
    const stale=!!accepted || !!request;
    reset();
    buttons();
    hint(stale);
  }
  for (const input of [host,listen]) {
    input.oninput=edit;
    input.onkeydown=event=>{
      if (event.key==='Enter' && !event.isComposing) {
        event.preventDefault();
        generate();
      }
    };
  }
  copy.onclick=async()=>{
    const result=accepted;
    if (!result || result.host_port!==readPort(host.value) || result.listen_port!==readPort(listen.value)) return edit();
    try {
      await navigator.clipboard.writeText(result.command);
      if (accepted===result) notify('命令已复制。服务器端口尚未改变。','ready');
    } catch {
      if (accepted!==result || !d.open) return;
      command.focus();
      command.select();
      command.setSelectionRange(0,command.value.length);
      notify('无法自动复制。已选中命令，请按 Ctrl+C、⌘C 或长按复制。','warning');
    }
  };
  retry.onclick=load;
  plan.onclick=generate;
  d.addEventListener('close',reset,{once:true});
  load();
}

// The only HTML sink accepts branded fragments. All other interpolations are text.
class Fragment {
  constructor(value) { this.value = value; }
}
const entities = { '&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;' };
function encode(value) {
  if (value instanceof Fragment) return value.value;
  if (Array.isArray(value)) return value.map(encode).join('');
  if (value == null || value === false) return '';
  return String(value).replace(/[&<>"']/g, c => entities[c]);
}
export function html(parts, ...values) {
  return new Fragment(parts.reduce((s, part, i) => s + part + encode(values[i]), ''));
}
export const $ = (query, where = document) => where.querySelector(query);
export function paint(target, content) {
  (typeof target === 'string' ? $(target) : target).innerHTML = encode(content);
}
export const shortId = id => {
  const text=String(id ?? '');
  return text.length>12 ? text.slice(0,4)+'…'+text.slice(-5) : text;
};
export const nameOf = path => String(path || '').split('/').pop();
export const pieces = text => text.split(/[,，、\n]/).map(t => t.trim()).filter(Boolean);
export const fmt = n => n == null ? '—' : Number(n).toLocaleString('zh-CN');
export const date = epoch => epoch ? new Date(Number(epoch) * 1000).toLocaleString('zh-CN', {
  month:'short',day:'numeric',hour:'2-digit',minute:'2-digit',hour12:false
}) : '—';
export function bytes(n) {
  if (!Number.isFinite(n) || n < 0) return '—';
  if (!n) return '0 B';
  const i = Math.min(4, Math.max(0, Math.floor(Math.log(n) / Math.log(1024))));
  return (n / 1024 ** i).toFixed(i ? 1 : 0) + ' ' + ['B','KiB','MiB','GiB','TiB'][i];
}
export const list = value => Array.isArray(value) ? value : [];
export const entries = value => !value || typeof value !== 'object' ? [] : Object.entries(value);
export const kindText = {biomod:'biomod2 独立工具',enmeval:'ENMeval 模型评估',prepare:'数据核查',validate:'仅交叉验证',train:'训练与投影',project:'归档投影',assemble:'重组与投影'};
export const stateText = {queued:'排队中',running:'运行中',cancelling:'正在取消',cancelled:'已取消',failed:'未完成',completed:'已完成'};
export const active = r => ['queued','running','cancelling'].includes(r?.status);
export const stateBadge = status => html`<span class="badge ${status}">${stateText[status] || '状态未知'}</span>`;
export const option = (key, name, current) => html`<option value="${key}" ${String(current ?? '')===String(key) && 'selected'}>${name}</option>`;
export const message = (text, type = 'info') => html`<p class="notice ${type}">${text}</p>`;

const paths = {
  biomod:'M3 4h18v16H3zM3 10h18M10 10v10M15 14h2m-2 3h2',
  logo:'M2 14c3-6 6-7 10-7s7-1 10-5M2 19c3-6 6-7 10-7s7-1 10-5M5 22c2.5-4 4-5 8-5s6-1 9-5',
  home:'M3 10 12 3l9 7v10h-6v-7H9v7H3Z',
  projects:'M2 7V5h8l2 2h10v13H2Zm0 3h20',
  data:'M4 3h16v18H4zM4 9h16M4 15h16M10 9v12',
  enmeval:'M3 3v18h18M6 17l5-7 4 3 6-9M6 7v1m12 9v1',
  sampling:'M4 6h9M17 6h3M4 12h2M10 12h10M4 18h9M17 18h3M13 4h4v4h-4zM6 10h4v4H6zM13 16h4v4h-4z',
  models:'M9 3h6v5H9zM2 16h6v5H2zM16 16h6v5h-6zM12 8v4m-7 4v-4h14v4',
  projection:'m12 3 10 5-10 5L2 8zM2 12l10 5 10-5M2 16l10 5 10-5',
  results:'m3 6 6-3 6 3 6-3v15l-6 3-6-3-6 3zM9 3v15M15 6v15',
  history:'M3 12a9 9 0 1 0 2-5M2 3v5h5M12 7v5l4 2',
  plus:'M5 12h14M12 5v14', arrow:'M4 12h16m-6-6 6 6-6 6',
  close:'m6 6 12 12M18 6 6 18', next:'m9 5 7 7-7 7',
  download:'M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5',
  upload:'M12 16V4m-5 5 5-5 5 5M4 16v5h16v-5',
  refresh:'M4 10a8 8 0 0 1 14-3l2 3m0-6v6h-6M20 14a8 8 0 0 1-14 3l-2-3m0 6v-6h6',
  settings:'M12 3a9 9 0 1 0 0 18 9 9 0 1 0 0-18ZM8 12h.1m3.9 0h.1m3.9 0h.1',
  file:'M5 3h9l5 5v13H5zM14 3v6h5m-11 4h8m-8 4h5',
  open:'M5 12h14M12 5v14', search:'M16 16l5 5M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 0 1 15 0Z',
};
export function icon(key) {
  return html`<svg class="icon" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75" fill="none" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${paths[key] || ''}"/></svg>`;
}
let toastTimer;
export function toast(text) {
  clearTimeout(toastTimer);
  $('#toast').textContent = text;
  toastTimer = setTimeout(() => $('#toast').textContent = '', 3600);
}
export function dialog(title, body, confirm = '确定', wide = false) {
  const node = document.createElement('dialog');
  node.className = wide ? 'wide' : '';
  node.setAttribute('aria-label',title);
  paint(node, html`<form method="dialog">
    <header><h2>${title}</h2><button type="button" class="icon-button" aria-label="关闭" data-dismiss>${icon('close')}</button></header>
    <div class="dialog-body">${body}</div>
    <footer><div class="inline-error" role="alert"></div>
      <button type="button" data-dismiss class="utility">取消</button>
      <button type="submit" class="primary">${confirm}</button></footer>
    </form>`);
  document.body.append(node);
  node.querySelectorAll('[data-dismiss]').forEach(el => el.onclick = () => node.close());
  node.addEventListener('close', () => node.remove(), {once:true});
  node.showModal();
  return node;
}
export function ask(title, body, submit = '确定', check, wide = false, bind) {
  return new Promise(resolve => {
    const d = dialog(title,body,submit,wide);
    bind?.(d);
    let value = null;
    $('form',d).onsubmit = e => {
      e.preventDefault();
      try {
        const data = new FormData(e.target);
        value = check ? check(data) : data;
        // A native close event can arrive after a later keyboard command.
        d.close();
        resolve(value);
      } catch (error) {
        $('.inline-error', d).textContent = error.message;
      }
    };
    d.onclose = () => resolve(value);
  });
}
export function tabular(headers, rows) {
  if (!headers?.length) return message('该表没有可显示的字段。');
  return html`<div class="table-scroll" tabindex="0" aria-label="表格，可横向滚动"><table>
    <thead><tr>${headers.map(h => html`<th scope="col">${h}</th>`)}</tr></thead>
    <tbody>${list(rows).map(r => html`<tr>${list(r).map(v => html`<td>${v ?? '—'}</td>`)}</tr>`)}</tbody>
  </table></div>`;
}

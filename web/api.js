import {$,bytes,dialog,html,toast} from './ui.js';

const KEY = 'sdmflow.access';
export const session = {
  get: () => sessionStorage.getItem(KEY) || '',
  set: token => sessionStorage.setItem(KEY, token),
  clear: () => sessionStorage.removeItem(KEY)
};
export const query = values => new URLSearchParams(values).toString();
export const segment = id => encodeURIComponent(String(id));
export const runPath = (id, suffix = '') => 'runs/' + segment(id) + suffix;

export async function api(path, {method = 'GET', json, file, stream, signal, login = false} = {}) {
  const headers = new Headers();
  const token = path === 'health' ? '' : session.get();
  if (token) headers.set('Authorization', 'Bearer ' + token);
  if (json !== undefined) headers.set('Content-Type','application/json');
  if (file) headers.set('Content-Type','application/octet-stream');
  let response;
  try {
    response = await fetch('/api/' + path, {
      method, headers, cache:'no-store', redirect:'error', credentials:'omit',
      body:json === undefined ? file : JSON.stringify(json), signal
    });
  } catch (error) {
    if (error.name === 'AbortError') throw error;
    throw new Error('连接中断。请检查网络，并在任务历史中核对是否已经提交。');
  }
  if (!response.ok) {
    const issue = await response.json().catch(() => ({}));
    if (response.status === 401 && !login && token && token === session.get()) {
      window.dispatchEvent(new Event('sdm-expired'));
    }
    const error = new Error(issue.message || '请求未完成，状态码 ' + response.status);
    error.code = issue.code;
    error.status = response.status;
    throw error;
  }
  if (stream) return response;
  return response.status === 204 ? null : response.json();
}
export const post = (path, json) => api(path, {method:'POST', json});
export function saveBlob(name, chunks, type='application/octet-stream') {
  const blob = new Blob(chunks,{type});
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = name;
  document.body.append(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

// Larger responses require a streaming file destination. A missing Content-Length
// never disables the limit on the in-memory fallback.
const MEMORY_LIMIT=200_000_000;
const unavailable='结果超过 200 MB。请在支持文件流写入的浏览器（如新版 Edge 或 Chrome）中通过 HTTPS 或 localhost 访问，或单独下载较小的输出文件。';
export async function download(path, name, expected) {
  const big = expected>MEMORY_LIMIT || expected==null;
  const canStream = window.isSecureContext && typeof window.showSaveFilePicker==='function';
  if (expected>MEMORY_LIMIT && !canStream) throw new Error(unavailable);
  let destination;
  if (big && canStream) {
    try { destination=await window.showSaveFilePicker({suggestedName:name.replace(/[\\/:*?"<>|]/g,'_')}); }
    catch (error) {
      if (error.name==='AbortError') return;
      throw new Error('未取得文件保存权限。'+error.message);
    }
  }
  const controller=new AbortController();
  const d=dialog('正在下载',html`<p>${name}</p><progress aria-label="下载进度"></progress>
    <small role="status">正在准备文件…</small>`,'取消下载');
  const status=$('small',d), bar=$('progress',d);
  $('footer [data-dismiss]',d).hidden=true;
  $('form',d).onsubmit=e=>{e.preventDefault();controller.abort();d.close();};
  d.onclose=()=>controller.abort();
  let writer, reader;
  try {
    const response=await api(path,{stream:true,signal:controller.signal});
    const total=Number(response.headers.get('Content-Length'));
    if (total>MEMORY_LIMIT && !destination) throw new Error(unavailable);
    if (!response.body) throw new Error('浏览器无法读取文件流。');
    if (total>0) bar.max=total;
    if (destination) writer=await destination.createWritable();
    reader=response.body.getReader();
    const chunks=[];
    let count=0, updated=0;
    while (true) {
      const {done,value}=await reader.read();
      if (done) break;
      count+=value.byteLength;
      if (writer) await writer.write(value);
      else {
        if (count>MEMORY_LIMIT) throw new Error(unavailable);
        chunks.push(value);
      }
      const now=performance.now();
      if (!updated || now-updated>120) {
        if (total>0) bar.value=count;
        status.textContent='已传输 '+bytes(count)+(total>0?' / '+bytes(total):'');
        updated=now;
      }
    }
    if (controller.signal.aborted) throw new DOMException('下载已取消','AbortError');
    if (total>0 && total!==count) throw new Error('接收的文件大小不完整，请重试。');
    if (writer) await writer.close(); else saveBlob(name,chunks);
    toast(writer?'文件已保存':'已交给浏览器保存');
  } catch (error) {
    const cancelled=controller.signal.aborted || error.name==='AbortError';
    controller.abort();
    await writer?.abort().catch(()=>{});
    await reader?.cancel().catch(()=>{});
    if (!cancelled) throw error;
  } finally {
    if (d.open) d.close();
  }
}

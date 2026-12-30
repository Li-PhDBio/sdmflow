import {api, query} from './api.js';
import {$, bytes, dialog, html, icon, list, message, nameOf, paint} from './ui.js';

const accepted = {csv:'.csv', raster:'.tif,.tiff', either:'.csv,.tif,.tiff'};
function eligible(name, type) {
  return accepted[type].split(',').some(ext => name.toLowerCase().endsWith(ext));
}
function batchName() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)),
    n => n.toString(16).padStart(2, '0')).join('');
}
function validate(paths, type, multiple) {
  if (!paths.length) throw new Error('请先选择文件。');
  if (!multiple && paths.length !== 1) throw new Error('此处只需一个文件。');
  if (paths.some(path => !eligible(path, type))) throw new Error('请选择 ' + accepted[type] + ' 文件。');
  if (type === 'either' && paths.length > 1 && paths.some(p => eligible(p,'csv'))) {
    throw new Error('请选择一个 CSV 或一组 GeoTIFF，不能混选。');
  }
}

// All paths used in a project originate from the server. Closing cancels outstanding I/O.
export function chooseFiles({title, type, multiple = false, initial = [], limit}) {
  return new Promise(resolve => {
    const selected = new Set(initial.filter(Boolean));
    const d = dialog(title,html`
      <div class="row split">
        <label class="button utility" for="upload">${icon('upload')} 上传本机文件</label>
        <input id="upload" class="sr" type="file" accept="${accepted[type]}" ${multiple && 'multiple'}>
        <small>${accepted[type]} · 单个文件上限 ${bytes(limit)}</small>
      </div>
      <div class="picker" id="drop-zone">
        <div class="crumbs" aria-label="目录路径"></div>
        <div class="filetools"><input type="search" id="find-file" aria-label="筛选文件" placeholder="筛选当前目录，或将本机文件拖入这里"></div>
        <div class="file-list" aria-label="服务器文件"></div>
      </div>
      <div class="selection"></div><small class="transfer" role="status"></small>`,'使用所选文件',true);
    const ok = $('button[type=submit]',d);
    ok.id = 'files-confirm';
    const err = $('.inline-error',d);
    const transfer = $('.transfer',d);
    const input = $('#upload',d);
    const search = $('#find-file',d);
    const items = $('.file-list',d);
    let entries = [], path = '', visible = 200, response = null, uploading = false, browse;
    const transferController = new AbortController();

    function updateSelection() {
      ok.disabled = uploading || !selected.size;
      const values = [...selected];
      paint($('.selection',d),html`<div class="row split"><b>已选 ${values.length} 项</b>
        ${values.length > 0 && html`<button type="button" class="link" data-clear>清空选择</button>`}</div>
        <div class="chips">${values.slice(0, 40).map(p => html`
          <button type="button" class="chip" title="${p}" data-remove="${p}">${nameOf(p)} ${icon('close')}</button>`)}
        ${values.length > 40 && html`<small>另有 ${values.length - 40} 项</small>`}</div>`);
    }
    function renderList() {
      const part = search.value.trim().toLowerCase();
      const filtered = entries.filter(e => e.name.toLowerCase().includes(part));
      paint(items,html`${filtered.slice(0,visible).map(entry => entry.dir
        ? html`<button type="button" class="file-line folder" data-directory="${entry.path}">
          ${icon('projects')}<span>${entry.name}</span>${icon('next')}</button>`
        : html`<label class="file-line">
          <input type="${multiple ? 'checkbox' : 'radio'}" name="chosen" value="${entry.path}"
            ${selected.has(entry.path) && 'checked'} ${!eligible(entry.name,type) && 'disabled'}>
          <span>${entry.name}</span><small>${bytes(entry.size)}</small></label>`)}
        ${!filtered.length && html`<p class="empty">没有匹配的文件。可选择其他目录或上传本机文件。</p>`}
        ${filtered.length > visible && html`<button type="button" class="link" data-more>再显示 200 项</button>`}`);
    }
    async function load(next) {
      browse?.abort();
      browse = new AbortController();
      const controller = browse;
      err.textContent = '';
      items.setAttribute('aria-busy','true');
      try {
        const data = await api('files?' + query({path:next}), {signal:controller.signal});
        if (controller.signal.aborted || !d.open) return;
        entries = list(data.entries);
        path = data.path || '';
        visible = 200;
        search.value = '';
        const parts = path.split('/').filter(Boolean);
        paint($('.crumbs',d),html`<button type="button" class="link" data-directory="">服务器文件</button>
          ${parts.map((part,i) => html`${icon('next')}<button type="button" class="link"
            data-directory="${parts.slice(0, i+1).join('/')}">${part}</button>`)}`);
        renderList();
        items.scrollTop = 0;
      } catch (error) {
        if (!controller.signal.aborted) err.textContent = error.message;
      } finally { if (browse === controller) items.removeAttribute('aria-busy'); }
    }
    async function upload(files) {
      if (uploading || !files.length) return;
      err.textContent = '';
      let done = 0;
      try {
        const names = files.map(file => file.name);
        validate(names, type, multiple);
        const invalid = files.find(file => file.size === 0 || file.size > limit || new TextEncoder().encode(file.name).length > 180);
        if (invalid) throw new Error(invalid.name + ' 为空、超过上传上限或文件名过长。');
        if (new Set(names).size !== names.length) throw new Error('本批文件存在同名项，请分开上传。');
        const batch = batchName();
        uploading = true;
        input.disabled = true;
        $('#drop-zone',d).inert = true;
        updateSelection();
        for (const file of files) {
          transfer.textContent = '正在上传 ' + (done + 1) + ' / ' + files.length + '　' + file.name;
          const result = await api('upload?' + query({batch, name:file.name}),
            {method:'PUT',file,signal:transferController.signal});
          if (!multiple) selected.clear();
          selected.add(result.path);
          done++;
        }
        transfer.textContent = '已上传并选中 ' + done + ' 个文件。';
        await load('uploads/' + batch);
      } catch (error) {
        if (error.name !== 'AbortError') {
          err.textContent = error.message;
          transfer.textContent = done ? '已保留成功上传的 ' + done + ' 项。' : '';
        }
      } finally {
        uploading = false;
        input.disabled = false;
        input.value = '';
        $('#drop-zone',d).inert = false;
        updateSelection();
      }
    }
    search.oninput = () => { visible = 200; renderList(); };
    search.onkeydown = e => { if (e.key === 'Enter') e.preventDefault(); };
    input.onchange = () => upload([...input.files]);
    d.ondragover = e => { e.preventDefault(); d.classList.add('drop-active'); };
    d.ondragleave = e => { if (!d.contains(e.relatedTarget)) d.classList.remove('drop-active'); };
    d.ondrop = e => {
      e.preventDefault();
      d.classList.remove('drop-active');
      upload([...e.dataTransfer.files]);
    };
    d.onclick = e => {
      const b = e.target.closest('button');
      if (!b || uploading) return;
      if (b.hasAttribute('data-directory')) load(b.dataset.directory);
      else if (b.hasAttribute('data-more')) { visible += 200; renderList(); }
      else if (b.hasAttribute('data-clear') || b.hasAttribute('data-remove')) {
        if (b.hasAttribute('data-clear')) selected.clear(); else selected.delete(b.dataset.remove);
        renderList();
        updateSelection();
      }
    };
    items.onchange = e => {
      if (!multiple) selected.clear();
      if (e.target.checked) selected.add(e.target.value); else selected.delete(e.target.value);
      updateSelection();
    };
    $('form',d).onsubmit = e => {
      e.preventDefault();
      try {
        if (uploading) return;
        validate([...selected],type,multiple);
        response = [...selected];
        d.close();
        resolve(response);
      } catch (error) { err.textContent = error.message; }
    };
    d.onclose = () => { transferController.abort(); browse?.abort(); resolve(response); };
    updateSelection();
    load('');
  });
}

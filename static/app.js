(() => {
  'use strict';

  const gallery = document.getElementById('gallery');
  if (!gallery) return;

  const isAdmin = document.body.dataset.admin === 'true';
  const dialog = document.getElementById('lightbox');
  const dialogImage = document.getElementById('lightbox-img');

  const items = Array.from(gallery.querySelectorAll('.item')).map((element) => {
    const img = element.querySelector('img');
    const width = Number(img?.getAttribute('width')) || 1;
    const height = Number(img?.getAttribute('height')) || 1;
    return {
      el: element,
      img,
      id: element.dataset.id,
      full: element.dataset.full,
      ratio: width / height,
    };
  });

  let currentId = null;
  let lastWidth = 0;
  let frame = 0;

  function scheduleLayout() {
    if (frame) return;
    frame = requestAnimationFrame(layout);
  }

  function layout() {
    frame = 0;
    const width = Math.floor(gallery.getBoundingClientRect().width);
    if (width < 40) return;
    lastWidth = width;

    const target = Math.max(140, Math.min(320, width / 5));
    const min = target * 0.68;
    const max = target * 1.28;

    const count = items.length;
    const sums = new Float64Array(count + 1);
    for (let index = 0; index < count; index += 1) {
      sums[index + 1] = sums[index] + items[index].ratio;
    }

    const rows = [];
    let start = 0;

    while (start < count) {
      let best = -1;
      let bestDiff = Infinity;
      let last = start;

      for (let end = start; end < count; end += 1) {
        const height = width / (sums[end + 1] - sums[start]);
        last = end;
        if (height >= min && height <= max) {
          const difference = Math.abs(height - target);
          if (difference < bestDiff) {
            bestDiff = difference;
            best = end;
          }
        }
        if (height < min) break;
        if (height <= target) break;
      }

      const end = best >= 0 ? best : last;
      const totalRatio = sums[end + 1] - sums[start];
      let height = width / totalRatio;
      let fillsWidth = true;

      if (height > max) {
        height = max;
        fillsWidth = false;
      } else if (height < min && end > start) {
        height = min;
        fillsWidth = false;
      }

      rows.push({ start, end, height, fillsWidth });
      start = end + 1;
    }

    const fragment = document.createDocumentFragment();
    gallery.classList.add('ready');

    for (const row of rows) {
      const rowElement = document.createElement('div');
      rowElement.className = 'row';
      const height = Math.round(row.height * 100) / 100;
      rowElement.style.height = `${height}px`;

      let used = 0;
      for (let index = row.start; index <= row.end; index += 1) {
        const item = items[index];
        const isLast = index === row.end;
        let itemWidth = Math.round(height * item.ratio * 100) / 100;

        if (row.fillsWidth && isLast) {
          itemWidth = Math.max(1, Math.round((width - used) * 100) / 100);
        }

        item.el.style.width = `${itemWidth}px`;
        item.el.style.height = `${height}px`;
        used += itemWidth;
        rowElement.append(item.el);
      }

      fragment.append(rowElement);
    }

    gallery.replaceChildren(fragment);
  }

  if ('ResizeObserver' in window) {
    const observer = new ResizeObserver(() => {
      const width = Math.floor(gallery.getBoundingClientRect().width);
      if (width !== lastWidth) scheduleLayout();
    });
    observer.observe(gallery);
  }

  window.addEventListener('resize', scheduleLayout, { passive: true });

  // ---------------------------------------------------------------- lightbox

  if (dialog && dialogImage) {
    gallery.addEventListener('click', (event) => {
      const target = event.target instanceof Element ? event.target.closest('.item') : null;
      if (!target) return;

      const item = items.find((entry) => entry.el === target);
      if (!item) return;

      currentId = item.id;
      dialogImage.src = item.full;
      dialog.showModal();
    });

    dialog.addEventListener('click', (event) => {
      if (event.target === dialog || event.target === dialogImage) closeLightbox();
    });

    dialog.addEventListener('close', () => {
      dialogImage.removeAttribute('src');
      currentId = null;
      resetDelete();
    });
  }

  function closeLightbox() {
    if (dialog?.open) dialog.close();
  }

  // ------------------------------------------------------------------ admin

  const status = document.getElementById('status');
  const count = (value) => `${value} ${value === 1 ? 'image' : 'images'}`;

  function setStatus(text) {
    if (status) status.textContent = text;
  }

  function setCount() {
    setStatus(count(items.length));
  }

  let statusSequence = 0;

  function flashStatus(text, milliseconds = 3600) {
    const sequence = (statusSequence += 1);
    setStatus(text);
    setTimeout(() => {
      if (sequence === statusSequence) setCount();
    }, milliseconds);
  }

  if (!isAdmin) {
    layout();
    return;
  }

  const deleteButton = document.getElementById('delete-btn');
  const fileInput = document.getElementById('file-input');
  const uploadButton = document.getElementById('upload-btn');
  const dropzone = document.getElementById('dropzone');
  const toastElement = document.getElementById('toast');

  let armed = false;
  let armTimer = 0;
  let toastTimer = 0;
  let uploading = false;

  function resetDelete() {
    armed = false;
    clearTimeout(armTimer);
    if (!deleteButton) return;
    deleteButton.textContent = 'Delete';
    deleteButton.classList.remove('armed');
  }

  function toast(message) {
    if (!toastElement) return;
    toastElement.textContent = message;
    toastElement.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      toastElement.hidden = true;
    }, 4200);
  }

  deleteButton?.addEventListener('click', async () => {
    if (!currentId) return;

    if (!armed) {
      armed = true;
      deleteButton.textContent = 'Confirm delete';
      deleteButton.classList.add('armed');
      armTimer = setTimeout(resetDelete, 3000);
      return;
    }

    resetDelete();
    deleteButton.disabled = true;
    const id = currentId;

    try {
      const response = await fetch(`/api/admin/images/${id}`, {
        method: 'DELETE',
        headers: { 'X-Requested-With': 'imgbored' },
      });

      if (!response.ok) {
        throw new Error((await response.text()) || response.statusText);
      }

      const index = items.findIndex((entry) => entry.id === id);
      if (index >= 0) items.splice(index, 1);

      closeLightbox();
      layout();
      setCount();
      toast('Image removed');
    } catch (error) {
      toast(`Delete failed: ${error.message}`);
    } finally {
      deleteButton.disabled = false;
    }
  });

  function addItem(row) {
    const element = document.createElement('figure');
    element.className = 'item';
    element.dataset.id = row.id;
    element.dataset.full = `/media/${row.id}.jpg`;

    const img = document.createElement('img');
    img.src = `/thumb/${row.id}.jpg`;
    img.width = row.thumb_width;
    img.height = row.thumb_height;
    img.alt = '';
    img.loading = 'eager';
    img.decoding = 'async';

    element.append(img);
    items.unshift({
      el: element,
      img,
      id: row.id,
      full: element.dataset.full,
      ratio: row.thumb_width / row.thumb_height,
    });
  }

  async function uploadFiles(fileList) {
    if (uploading) return;

    const files = Array.from(fileList).filter(
      (file) => /^image\//.test(file.type) || /\.(jpe?g|png|webp)$/i.test(file.name),
    );
    if (!files.length) return;

    uploading = true;
    if (uploadButton) uploadButton.disabled = true;

    let added = 0;
    let failed = 0;

    for (let index = 0; index < files.length; index += 1) {
      setStatus(`Uploading ${index + 1}/${files.length}...`);
      const body = new FormData();
      body.append('file', files[index], files[index].name || 'image');

      try {
        const response = await fetch('/api/admin/upload', {
          method: 'POST',
          body,
          headers: { 'X-Requested-With': 'imgbored' },
        });

        if (!response.ok) {
          throw new Error((await response.text()) || response.statusText);
        }

        const rows = await response.json();
        for (const row of rows) addItem(row);
        added += rows.length;
        layout();
      } catch (error) {
        failed += 1;
        console.error(error);
      }
    }

    uploading = false;
    if (uploadButton) uploadButton.disabled = false;

    setCount();
    if (failed) {
      flashStatus(`${added} added, ${failed} failed`);
      toast(`${failed} upload${failed === 1 ? '' : 's'} failed`);
    } else {
      flashStatus(`${added} added`);
    }
  }

  uploadButton?.addEventListener('click', () => fileInput?.click());

  fileInput?.addEventListener('change', () => {
    if (fileInput.files?.length) uploadFiles(fileInput.files);
    fileInput.value = '';
  });

  if (dropzone) {
    let depth = 0;
    const hasFiles = (event) =>
      Array.from(event.dataTransfer?.types || []).includes('Files');

    window.addEventListener('dragenter', (event) => {
      if (!hasFiles(event)) return;
      event.preventDefault();
      depth += 1;
      dropzone.hidden = false;
    });

    window.addEventListener('dragover', (event) => {
      event.preventDefault();
      if (!hasFiles(event)) return;
      if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy';
    });

    window.addEventListener('dragleave', (event) => {
      if (!hasFiles(event)) return;
      depth = Math.max(0, depth - 1);
      if (depth === 0) dropzone.hidden = true;
    });

    window.addEventListener('drop', (event) => {
      event.preventDefault();
      if (!hasFiles(event)) return;
      depth = 0;
      dropzone.hidden = true;
      if (event.dataTransfer?.files?.length) uploadFiles(event.dataTransfer.files);
    });
  }

  layout();
})();

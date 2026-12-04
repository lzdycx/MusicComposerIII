/* ============================================================
   Music Composer III — icons.js
   内联 SVG 图标（24×24 描边风格），不依赖任何外部字体或网络资源。
   用法：<svg class="ic"><use href="#i-play"/></svg>
   ============================================================ */
(function () {
  'use strict';
  const MC = (window.MC = window.MC || {});
  const FILL = 'fill="currentColor"';

  const I = {
    /* —— 走带 —— */
    play: `<path d="M8.5 5.5v13l10-6.5z" ${FILL}/>`,
    pause: '<path d="M8.5 5.5v13M15.5 5.5v13" stroke-width="3.2"/>',
    stop: `<rect x="6.5" y="6.5" width="11" height="11" rx="1.5" ${FILL}/>`,
    record: `<circle cx="12" cy="12" r="6" ${FILL}/>`,
    toStart: `<path d="M6 5.5v13" stroke-width="2.4"/><path d="M18.5 6v12L10 12z" ${FILL}/>`,
    loop: '<path d="M16.5 3L20 6.5 16.5 10"/><path d="M4 11V9.5a3 3 0 0 1 3-3h13"/><path d="M7.5 21L4 17.5 7.5 14"/><path d="M20 13v1.5a3 3 0 0 1-3 3H4"/>',
    metronome: '<path d="M9.2 3.5h5.6l4 17H5.2z"/><path d="M12 14.5l6-9.5"/><path d="M7.4 13h9.2"/>',

    /* —— 编辑 —— */
    undo: '<path d="M8.5 13.5L4 9l4.5-4.5"/><path d="M4 9h10a5.5 5.5 0 0 1 0 11h-3.5"/>',
    redo: '<path d="M15.5 13.5L20 9l-4.5-4.5"/><path d="M20 9H10a5.5 5.5 0 0 0 0 11h3.5"/>',
    cursor: '<path d="M5.5 3.5l13 8-5.6 1.4-2.4 5.6z"/>',
    pencil: '<path d="M4 20l1.2-4.6L16.6 4a2 2 0 0 1 2.9 0l.5.5a2 2 0 0 1 0 2.9L8.6 18.8z"/><path d="M14.5 6.2l3.3 3.3"/>',
    eraser: '<path d="M8.5 19.5l-4.6-4.6a1.5 1.5 0 0 1 0-2.1l8.9-8.9a1.5 1.5 0 0 1 2.1 0l5.2 5.2a1.5 1.5 0 0 1 0 2.1l-8.3 8.3z"/><path d="M8 8.7l7.3 7.3"/><path d="M8.5 19.5H20"/>',
    scissors: '<circle cx="6.5" cy="6.5" r="2.7"/><circle cx="6.5" cy="17.5" r="2.7"/><path d="M8.6 8.4L20 19"/><path d="M8.6 15.6L20 5"/>',
    mute: '<path d="M11 5.5L6.5 9h-3v6h3l4.5 3.5z"/><path d="M16 9.5l5 5"/><path d="M21 9.5l-5 5"/>',
    volume: '<path d="M11 5.5L6.5 9h-3v6h3l4.5 3.5z"/><path d="M15 9a4.2 4.2 0 0 1 0 6"/><path d="M17.8 6.2a8.2 8.2 0 0 1 0 11.6"/>',
    magnet: '<path d="M5 3.5V12a7 7 0 0 0 14 0V3.5h-4.2V12a2.8 2.8 0 0 1-5.6 0V3.5z"/><path d="M5 7.5h4.2"/><path d="M14.8 7.5H19"/>',
    copy: '<rect x="8.5" y="8.5" width="11.5" height="11.5" rx="2"/><path d="M15.5 8.5V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7.5a2 2 0 0 0 2 2h2.5"/>',
    paste: '<rect x="5" y="5" width="14" height="15.5" rx="2"/><rect x="9" y="3" width="6" height="4" rx="1"/><path d="M9 12h6"/><path d="M9 15.5h4"/>',
    duplicate: '<rect x="4" y="8" width="11.5" height="11.5" rx="2"/><path d="M9 4.5h8.5a2 2 0 0 1 2 2V15"/><path d="M9.8 11.2v5"/><path d="M7.3 13.7h5"/>',
    split: '<path d="M12 3v18" stroke-dasharray="2.6 2.6"/><rect x="3" y="8" width="6" height="8" rx="1.5"/><rect x="15" y="8" width="6" height="8" rx="1.5"/>',
    trash: '<path d="M4 7h16"/><path d="M9.5 7V4.5h5V7"/><path d="M6.5 7l.9 12.5h9.2L17.5 7"/><path d="M10 11v5"/><path d="M14 11v5"/>',
    wand: '<path d="M4 20L15.5 8.5"/><path d="M14 4.2v2M14 11v2M9.7 8.6h2M16.3 8.6h2"/><path d="M19 15.5v2.4M17.8 16.7h2.4"/>',
    grid: '<rect x="4" y="4" width="16" height="16" rx="2"/><path d="M4 9.5h16M4 14.5h16M9.5 4v16M14.5 4v16"/>',

    /* —— 视图 / 导航 —— */
    zoomIn: '<circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5l5 5"/><path d="M10.5 8v5"/><path d="M8 10.5h5"/>',
    zoomOut: '<circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5l5 5"/><path d="M8 10.5h5"/>',
    fit: '<path d="M4 9V5h4"/><path d="M20 9V5h-4"/><path d="M4 15v4h4"/><path d="M20 15v4h-4"/><rect x="8.5" y="9.5" width="7" height="5" rx="1"/>',
    maximize: '<path d="M4 9V4h5"/><path d="M20 9V4h-5"/><path d="M4 15v5h5"/><path d="M20 15v5h-5"/>',
    minimize: '<path d="M9 4v5H4"/><path d="M15 4v5h5"/><path d="M9 20v-5H4"/><path d="M15 20v-5h5"/>',
    panelLeft: '<rect x="3" y="4.5" width="18" height="15" rx="2"/><path d="M9 4.5v15"/>',
    panelRight: '<rect x="3" y="4.5" width="18" height="15" rx="2"/><path d="M15 4.5v15"/>',
    layers: '<path d="M12 3.5l8.5 4.5-8.5 4.5L3.5 8z"/><path d="M3.5 12.2l8.5 4.5 8.5-4.5"/><path d="M3.5 16.2l8.5 4.5 8.5-4.5"/>',
    lock: '<rect x="5" y="10.5" width="14" height="9.5" rx="2"/><path d="M8 10.5V8a4 4 0 0 1 8 0v2.5"/>',
    scale: '<path d="M3 20h4.5v-4.5H12V11h4.5V6.5H21"/>',
    follow: '<path d="M6 4v16"/><path d="M10 12h10"/><path d="M16 8l4 4-4 4"/>',
    sun: '<circle cx="12" cy="12" r="3.6"/><path d="M12 3v2.2M12 18.8V21M3 12h2.2M18.8 12H21M5.6 5.6l1.6 1.6M16.8 16.8l1.6 1.6M5.6 18.4l1.6-1.6M16.8 7.2l1.6-1.6"/>',
    moon: '<path d="M20 14.2A8 8 0 1 1 9.8 4a6.4 6.4 0 0 0 10.2 10.2z"/>',
    help: '<circle cx="12" cy="12" r="8.5"/><path d="M9.4 9.6a2.7 2.7 0 1 1 4 2.4c-.9.5-1.4 1.1-1.4 2"/><path d="M12 16.8v.2"/>',
    info: '<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.5"/><path d="M12 7.6v.2"/>',
    search: '<circle cx="10.5" cy="10.5" r="6"/><path d="M15 15l5 5"/>',
    tour: '<circle cx="12" cy="12" r="8.5"/><path d="M15.5 8.5l-2 5-5 2 2-5z"/>',

    /* —— 通用符号 —— */
    plus: '<path d="M12 5v14"/><path d="M5 12h14"/>',
    minus: '<path d="M5 12h14"/>',
    x: '<path d="M6 6l12 12"/><path d="M18 6L6 18"/>',
    check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
    chevronDown: '<path d="M6 9l6 6 6-6"/>',
    chevronUp: '<path d="M6 15l6-6 6 6"/>',
    chevronRight: '<path d="M9 6l6 6-6 6"/>',
    chevronLeft: '<path d="M15 6l-6 6 6 6"/>',
    arrowUp: '<path d="M12 19V5"/><path d="M6 11l6-6 6 6"/>',
    refresh: '<path d="M20 12a8 8 0 1 1-2.6-5.9"/><path d="M20 4.5V10h-5.5"/>',
    arrowDown: '<path d="M12 5v14"/><path d="M6 13l6 6 6-6"/>',
    more: `<circle cx="5.5" cy="12" r="1.2" ${FILL}/><circle cx="12" cy="12" r="1.2" ${FILL}/><circle cx="18.5" cy="12" r="1.2" ${FILL}/>`,

    /* —— 文件 —— */
    fileNew: '<path d="M6.5 3.5H14l4.5 4.5v11a1.5 1.5 0 0 1-1.5 1.5H6.5A1.5 1.5 0 0 1 5 19V5a1.5 1.5 0 0 1 1.5-1.5z"/><path d="M13.5 3.5v5h5"/><path d="M12 12v5"/><path d="M9.5 14.5h5"/>',
    folder: '<path d="M3.5 7.5a2 2 0 0 1 2-2H9l2.2 2.5h7.3a2 2 0 0 1 2 2v7.5a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>',
    save: '<path d="M5.5 4H16l4 4v10.5a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 18.5v-13A1.5 1.5 0 0 1 5.5 4z"/><path d="M8 4v5h7V4"/><path d="M7.5 20v-6.5h9V20"/>',
    download: '<path d="M12 4v11.5"/><path d="M7 11l5 5 5-5"/><path d="M4.5 20h15"/>',
    upload: '<path d="M12 16V4.5"/><path d="M7 9l5-5 5 5"/><path d="M4.5 20h15"/>',
    import: '<path d="M4.5 11.5v6a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-6"/><path d="M12 4v10.5"/><path d="M8.5 11l3.5 3.5 3.5-3.5"/>',

    /* —— 乐器 / 音乐 —— */
    piano: `<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M9 13v6"/><path d="M15 13v6"/><path d="M7.6 5v8h2.8V5" ${FILL}/><path d="M13.6 5v8h2.8V5" ${FILL}/>`,
    drum: '<ellipse cx="12" cy="9" rx="8.5" ry="3.5"/><path d="M3.5 9v6.5c0 1.9 3.8 3.5 8.5 3.5s8.5-1.6 8.5-3.5V9"/><path d="M8 12.2v6"/><path d="M16 12.2v6"/>',
    guitar: '<circle cx="8.5" cy="15.5" r="5"/><circle cx="8.5" cy="15.5" r="1.2"/><path d="M12 12l8-8"/><path d="M17.5 3.5l3 3"/>',
    note: '<path d="M9 17.5V5.8l10.5-2.3v11.7"/><circle cx="6.5" cy="17.5" r="2.5"/><circle cx="17" cy="15.2" r="2.5"/>',
    waves: '<path d="M3 8c2-2.5 4-2.5 6 0s4 2.5 6 0 4-2.5 6 0"/><path d="M3 13c2-2.5 4-2.5 6 0s4 2.5 6 0 4-2.5 6 0"/><path d="M3 18c2-2.5 4-2.5 6 0s4 2.5 6 0 4-2.5 6 0"/>',
    wave: '<path d="M2.5 12c1.6-6.5 3.2-6.5 4.8 0s3.2 6.5 4.8 0 3.2-6.5 4.8 0 3.2 6.5 4.6 0"/>',
    saw: '<path d="M3 17L9.5 7v10L16 7v10l5-7.7"/>',
    wind: '<path d="M3 8.5h9.5a2.7 2.7 0 1 0-2.6-3.4"/><path d="M3 12.5h14.5a2.9 2.9 0 1 1-2.8 3.7"/><path d="M3 16.5h6"/>',
    chord: '<circle cx="8" cy="17.5" r="2.4"/><circle cx="8" cy="12" r="2.4"/><circle cx="8" cy="6.5" r="2.4"/><path d="M10.4 17.5V4"/><path d="M15 9h6"/><path d="M18 6v6"/>',
    sliders: '<path d="M6 4v5"/><path d="M6 13v7"/><path d="M12 4v9"/><path d="M12 17v3"/><path d="M18 4v3"/><path d="M18 11v9"/><path d="M3.8 11h4.4"/><path d="M9.8 15h4.4"/><path d="M15.8 9h4.4"/>',
    headphones: '<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3.5" y="14" width="4" height="6.5" rx="1.5"/><rect x="16.5" y="14" width="4" height="6.5" rx="1.5"/>',
    keyboard: '<rect x="2.5" y="6" width="19" height="12" rx="2"/><path d="M6.5 10h.01M10.2 10h.01M13.8 10h.01M17.5 10h.01M6.5 14h.01M17.5 14h.01"/><path d="M9.8 14h4.4"/>',
    midi: '<circle cx="12" cy="12" r="8.5"/><path d="M7.5 12h.01M9 8.6h.01M12 7.3h.01M15 8.6h.01M16.5 12h.01"/><path d="M10.5 20.2v-2h3v2"/>',
  };

  MC.ICONS = I;

  // 注入图标精灵，供 <use href="#i-xxx"> 引用
  const sprite = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  sprite.setAttribute('id', 'icon-sprite');
  sprite.setAttribute('aria-hidden', 'true');
  sprite.style.cssText = 'position:absolute;width:0;height:0;overflow:hidden';
  let html = '';
  for (const name in I) html += `<symbol id="i-${name}" viewBox="0 0 24 24">${I[name]}</symbol>`;
  sprite.innerHTML = html;
  document.body.insertBefore(sprite, document.body.firstChild);

  /** 返回图标的 HTML 字符串 */
  MC.icon = function (name, cls) {
    return `<svg class="ic${cls ? ' ' + cls : ''}" aria-hidden="true"><use href="#i-${name}"/></svg>`;
  };
  /** 返回图标的 DOM 节点 */
  MC.iconEl = function (name, cls) {
    const t = document.createElement('template');
    t.innerHTML = MC.icon(name, cls);
    return t.content.firstChild;
  };
  /** 用图标生成鼠标指针（白色描边 + 深色轮廓，深浅背景都清晰） */
  MC.iconCursor = function (name, hotX, hotY, fallback) {
    const inner = I[name];
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="22" height="22" viewBox="0 0 24 24" fill="none" ' +
      'stroke-linecap="round" stroke-linejoin="round">' +
      `<g stroke="#10131a" stroke-width="4.4">${inner}</g><g stroke="#ffffff" stroke-width="1.8">${inner}</g></svg>`;
    return `url("data:image/svg+xml,${encodeURIComponent(svg)}") ${hotX} ${hotY}, ${fallback || 'crosshair'}`;
  };
})();

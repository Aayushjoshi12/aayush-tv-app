/* ============================================================
   Aayush TV — Upgrade Pack v1 (27 Nov 2026)
   Easier watching for every section page:
   - Player toolbar: Fullscreen / Theater / Mini-player / PiP
   - Auto mini-player: keep watching while you scroll the list
   - Keyboard shortcuts for videos (K, F, M, J/L, arrows, 0-9)
   - Double-click / double-tap sides of a video to seek -/+10s
   - Remembers your volume across pages
   - Back-to-top button + header shadow on scroll
   Everything is defensive: if a page has no player, or anything
   fails, the page's own player keeps working untouched.
   Companion stylesheet: upgrade.css
   ============================================================ */
(function () {
  'use strict';

  /* ---------- config: player container per page ---------- */
  var WRAP_BY_PAGE = {
    'channels.html': '#player-wrap',
    'entertainment.html': '#playerWrap',
    'movies.html': '#watch-wrap',
    'india.html': '#ep-player'
  };
  var WRAP_PROBE = ['#player-wrap', '#playerWrap', '#watch-wrap', '#ep-player'];

  var state = {
    wrap: null, toolbar: null, spacer: null, miniBar: null, miniResize: null,
    mini: false, autoMini: true, manualMini: false, tickTimer: null, volApplied: {},
    persisted: false, miniHost: null, homeParent: null
  };

  function $(sel, root) { try { return (root || document).querySelector(sel); } catch (e) { return null; } }
  function pageName() {
    var p = (location.pathname || '').split('/').pop();
    return p || 'index.html';
  }
  function findWrap() {
    var sel = WRAP_BY_PAGE[pageName()];
    var el = sel ? $(sel) : null;
    if (el) return el;
    for (var i = 0; i < WRAP_PROBE.length; i++) { el = $(WRAP_PROBE[i]); if (el) return el; }
    return null;
  }
  function isShown(el) {
    if (!el || !el.getClientRects().length) return false;
    var cs = getComputedStyle(el);
    return cs.display !== 'none' && cs.visibility !== 'hidden';
  }
  function mediaIn(wrap) {
    if (!wrap) return null;
    var els = wrap.querySelectorAll('video, iframe');
    for (var i = 0; i < els.length; i++) if (isShown(els[i])) return els[i];
    return els[0] || null;
  }
  /* Mark the ACTUAL shown video/iframe (not hidden race
     candidates) + its holder chain, so Theater/Mini CSS can
     resize the real picture instead of only the container. */
  function markLiveMedia() {
    if (!state.wrap) return null;
    var old = state.wrap.querySelectorAll('.atv-live-media, .atv-live-holder');
    for (var i = 0; i < old.length; i++) old[i].classList.remove('atv-live-media', 'atv-live-holder');
    var m = mediaIn(state.wrap);
    if (!m) return null;
    m.classList.add('atv-live-media');
    var el = m.parentElement;
    while (el && el !== state.wrap) { el.classList.add('atv-live-holder'); el = el.parentElement; }
    return m;
  }
  function mainVideo() {
    if (state.wrap) { var v = state.wrap.querySelector('video'); if (v) return v; }
    var all = document.querySelectorAll('video');
    for (var i = 0; i < all.length; i++) if (isShown(all[i])) return all[i];
    return all[0] || null;
  }
  function isActive(wrap) {
    if (!wrap || !isShown(wrap)) return false;
    var m = mediaIn(wrap);
    if (!m) return false;
    if (m.tagName === 'VIDEO') return !m.paused && !m.ended && m.readyState >= 2;
    /* iframe embed: shown frame in an open wrap counts active;
       serials loads via location.replace so src attr may be absent */
    return isShown(m);
  }
  function playerTitle() {
    var pt = $('.player-title');
    if (pt && pt.textContent.trim()) return pt.textContent.trim().slice(0, 60);
    var sels = ['#playerTitle', '#now-playing', '#ep-title'];
    for (var i = 0; i < sels.length; i++) {
      var el = $(sels[i]);
      if (el && el.textContent.trim()) return el.textContent.trim().slice(0, 60);
    }
    return document.title.replace(/\s*[—|].*$/, '');
  }

  /* ---------- toast ---------- */
  var toastEl = null, toastTimer = null;
  function toast(msg) {
    try {
      if (!toastEl) {
        toastEl = document.createElement('div');
        toastEl.className = 'atv-toast';
        document.body.appendChild(toastEl);
      }
      toastEl.textContent = msg;
      toastEl.classList.add('show');
      clearTimeout(toastTimer);
      toastTimer = setTimeout(function () { toastEl.classList.remove('show'); }, 950);
    } catch (e) {}
  }

  /* ---------- toolbar ---------- */
  function buildToolbar(wrap) {
    var bar = document.createElement('div');
    bar.className = 'atv-toolbar';
    bar.innerHTML =
      '<span class="atv-tlabel">PLAYER</span>' +
      '<button type="button" class="atv-tbtn" data-act="fs">⛶ Fullscreen</button>' +
      '<button type="button" class="atv-tbtn" data-act="theater" aria-pressed="false">🎬 Theater</button>' +
      '<button type="button" class="atv-tbtn" data-act="mini" aria-pressed="false">📌 Mini player</button>' +
      '<button type="button" class="atv-tbtn" data-act="pip" style="display:none">🖼 Pop-out</button>';
    bar.addEventListener('click', function (e) {
      var btn = e.target.closest ? e.target.closest('.atv-tbtn') : null;
      if (!btn) return;
      playerAction(btn.getAttribute('data-act'), btn);
    });
    wrap.parentNode.insertBefore(bar, wrap);
    return bar;
  }
  function playerAction(act, btn) {
    if (!state.wrap) { state.wrap = findWrap(); if (!state.wrap) return; }
    if (act === 'fs') doFullscreen();
    else if (act === 'theater') {
      markLiveMedia();
      var on = document.body.classList.toggle('atv-theater');
      toast(on ? '🎬 Theater on' : '🎬 Theater off');
      syncMiniBtn();
      if (on && state.wrap) setTimeout(function(){ scrollWrapIntoView(state.wrap); }, 60);
    }
    else if (act === 'mini') {
      if (state.mini) { state.manualMini = false; exitMini(true); }
      else if (!isShown(state.wrap) || !mediaIn(state.wrap)) toast('▶ Play something first');
      else { state.autoMini = true; state.manualMini = true; enterMini(); }
    }
    else if (act === 'pip') doPiP();
  }
  /* Movies bottom bar (19 Dec) drives the same actions; the old
     PLAYER strip is not built on Movies any more. */
  window.__atvPlayerAction = playerAction;
  function inDialog(el) {
    return !!(el && el.closest && el.closest('[role="dialog"], .show-sheet, #detail-panel'));
  }
  function syncToolbar() {
    if (!state.toolbar || !state.wrap) return;
    /* Persisted mini lives in the body host; the toolbar stays
       in the (closed) dialog and must not follow it out. */
    if (state.persisted) { state.toolbar.style.display = 'none'; return; }
    /* The player wrap moves into the Netflix detail dialog after
       this toolbar is built (Movies #watch-wrap, Serials
       #playerWrap): follow it, or the strip stays outside the
       dialog clipped at its right edge. */
    if (state.wrap.parentNode &&
        (state.toolbar.parentNode !== state.wrap.parentNode ||
         state.toolbar.nextSibling !== state.wrap)) {
      state.wrap.parentNode.insertBefore(state.toolbar, state.wrap);
    }
    /* Mini inside a dialog is manual-only and stays until closed (19 Dec: auto-exit here made Mini a no-op in Movies/Serials). */
    var show = isShown(state.wrap);
    state.toolbar.style.display = show ? 'flex' : 'none';
    var pipBtn = state.toolbar.querySelector('[data-act="pip"]');
    if (pipBtn) {
      var v = state.wrap.querySelector('video');
      pipBtn.style.display = (v && isShown(v) && document.pictureInPictureEnabled && v.requestPictureInPicture) ? '' : 'none';
    }
  }
  function doFullscreen() {
    /* Server 5: fullscreen the .clean-wrap player ONLY. state.wrap
       (#watch-wrap) also holds the server buttons + note, so
       fullscreening it showed those around a ~half-width player
       (19 Dec). The clean-wrap fills the screen, keeps the embed
       label cropped and carries the auto-hide pill. Other servers
       (no clean-wrap) keep fullscreening the player container. */
    var clean = state.wrap ? state.wrap.querySelector('.clean-wrap') : null;
    var v = mainVideo();
    if (document.fullscreenElement || document.webkitFullscreenElement) {
      try { (document.exitFullscreen || document.webkitExitFullscreen).call(document); } catch (e) {}
      return;
    }
    /* Nested-iframe fullscreen (19 Dec round3): shell iframe already
       carries allow="fullscreen *; autoplay; encrypted-media; picture-in-picture" allowfullscreen (fs-allow-star); a rejected request
       on the clean-wrap (dialog/top-layer quirks) was swallowed
       silently, so Fullscreen looked dead. Try targets in order,
       each awaited, and say so honestly if all reject. */
    var dialog = state.wrap && state.wrap.closest ? state.wrap.closest('[role="dialog"], .show-sheet, #detail-panel, dialog') : null;
    var stage = state.wrap ? state.wrap.querySelector('.player-stage') : null;
    var targets = [];
    [clean, stage, state.wrap, dialog, document.documentElement].forEach(function (t) {
      if (t && targets.indexOf(t) < 0 && (t === document.documentElement || isShown(t))) targets.push(t);
    });
    (async function () {
      for (var i = 0; i < targets.length; i++) {
        var t = targets[i];
        try {
          if (t.requestFullscreen) await t.requestFullscreen();
          else if (t.webkitRequestFullscreen) t.webkitRequestFullscreen();
          else continue;
          if (document.fullscreenElement || document.webkitFullscreenElement) return;
        } catch (e) { try { console.warn('[fullscreen] target rejected', t.className || t.tagName, e && e.name); } catch (_) {} }
      }
      if (v && v.webkitEnterFullscreen) { try { v.webkitEnterFullscreen(); return; } catch (e) {} }
      toast('⛶ Fullscreen blocked by browser — tap the player fullscreen icon');
    })();
  }
  function doPiP() {
    var v = mainVideo();
    if (!v) return;
    try {
      if (document.pictureInPictureElement) document.exitPictureInPicture();
      else if (v.requestPictureInPicture) v.requestPictureInPicture();
    } catch (e) {}
  }

  /* ---------- mini player ---------- */
  function tagKeepChain(wrap) {
    var m = mediaIn(wrap);
    /* clear old tags */
    var old = wrap.querySelectorAll('.atv-keep');
    for (var i = 0; i < old.length; i++) old[i].classList.remove('atv-keep');
    var el = m;
    while (el && el !== wrap) { el.classList.add('atv-keep'); el = el.parentElement; }
  }
  function scrollWrapIntoView(wrap) {
    try {
      var sheet = wrap.closest ? wrap.closest('#detail-panel, .show-sheet, [role="dialog"]') : null;
      if (sheet && sheet !== wrap && sheet.scrollHeight > sheet.clientHeight) {
        var pr = sheet.getBoundingClientRect(), wr = wrap.getBoundingClientRect();
        sheet.scrollTo({ top: Math.max(0, sheet.scrollTop + (wr.top - pr.top) - 14), behavior: 'smooth' });
      } else wrap.scrollIntoView({ behavior: 'smooth', block: 'center' });
    } catch (e) {}
  }
  /* Corner resize: mini is anchored bottom-right, so the
     top-left corner grip grows it left/up. Width persists. */
  function miniWidthLimits() {
    var vw = window.innerWidth || 360, vh = window.innerHeight || 640;
    var max = Math.max(200, Math.min(760, vw - 16, (vh - 96) * 16 / 9));
    return { min: Math.min(240, max), max: max };
  }
  function applyMiniWidth(w, save) {
    if (!state.wrap) return;
    var lim = miniWidthLimits();
    w = Math.round(Math.max(lim.min, Math.min(lim.max, w)));
    /* w is outer width; content-box pages add padding/border
       on top of CSS width, which grew the mini every restore */
    var extra = 0;
    try {
      var cs = getComputedStyle(state.wrap);
      if (cs.boxSizing !== 'border-box')
        extra = Math.max(0, state.wrap.getBoundingClientRect().width - parseFloat(cs.width || '0'));
    } catch (e) {}
    state.wrap.style.setProperty('width', Math.max(0, w - extra) + 'px', 'important');
    state.wrap.style.setProperty('max-width', Math.max(0, w - extra) + 'px', 'important');
    if (save) { try { localStorage.setItem('atv-mini-w', String(w)); } catch (e) {} }
    return w;
  }
  function resetMiniWidth() {
    if (!state.wrap) return;
    state.wrap.style.removeProperty('width');
    state.wrap.style.removeProperty('max-width');
    try { localStorage.removeItem('atv-mini-w'); } catch (e) {}
  }
  function buildMiniResize(wrap) {
    var grip = document.createElement('button');
    grip.type = 'button';
    grip.className = 'atv-mini-resize';
    grip.title = 'Drag to resize mini player (double-click to reset)';
    grip.setAttribute('aria-label', 'Resize mini player. Drag, or use arrow keys. Double-click to reset size.');
    grip.innerHTML = '<span aria-hidden="true"></span>';
    var drag = null;
    grip.addEventListener('pointerdown', function (e) {
      if (e.pointerType === 'mouse' && e.button !== 0) return;
      e.preventDefault(); e.stopPropagation();
      drag = { x: e.clientX, y: e.clientY, w: wrap.getBoundingClientRect().width };
      try { grip.setPointerCapture(e.pointerId); } catch (err) {}
      document.body.classList.add('atv-mini-resizing');
    });
    grip.addEventListener('pointermove', function (e) {
      if (!drag) return;
      e.preventDefault(); e.stopPropagation();
      var delta = Math.max(drag.x - e.clientX, (drag.y - e.clientY) * 1.4);
      applyMiniWidth(drag.w + delta, false);
    });
    function endDrag(e) {
      if (!drag) return;
      drag = null;
      document.body.classList.remove('atv-mini-resizing');
      applyMiniWidth(wrap.getBoundingClientRect().width, true);
      if (e) e.stopPropagation();
    }
    grip.addEventListener('pointerup', endDrag);
    grip.addEventListener('pointercancel', endDrag);
    grip.addEventListener('click', function (e) { e.preventDefault(); e.stopPropagation(); });
    grip.addEventListener('dblclick', function (e) {
      e.preventDefault(); e.stopPropagation(); resetMiniWidth(); toast('📌 Mini size reset');
    });
    grip.addEventListener('keydown', function (e) {
      var w = wrap.getBoundingClientRect().width, step = e.shiftKey ? 48 : 16;
      if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') { e.preventDefault(); applyMiniWidth(w + step, true); }
      else if (e.key === 'ArrowRight' || e.key === 'ArrowDown') { e.preventDefault(); applyMiniWidth(w - step, true); }
      else if (e.key === 'Home' || e.key === '0') { e.preventDefault(); resetMiniWidth(); }
    });
    return grip;
  }
  function enterMini() {
    var wrap = state.wrap;
    if (!wrap || state.mini) return;
    markLiveMedia();
    tagKeepChain(wrap);
    var spacer = document.createElement('div');
    spacer.className = 'atv-spacer';
    spacer.style.height = wrap.offsetHeight + 'px';
    wrap.parentNode.insertBefore(spacer, wrap);
    state.spacer = spacer;

    var bar = document.createElement('div');
    bar.className = 'atv-mini-bar';
    bar.innerHTML = '<span class="atv-mini-title"></span>' +
      '<button type="button" data-mact="back" title="Back to player" aria-label="Back to player">⤢</button>' +
      '<button type="button" data-mact="close" title="Close mini player" aria-label="Close mini player">✕</button>';
    bar.querySelector('.atv-mini-title').textContent = playerTitle();
    bar.addEventListener('click', function (e) {
      var b = e.target.closest ? e.target.closest('button') : null;
      if (!b) return;
      e.stopPropagation();
      /* ✕ stops playback (19 Dec); ⤢ returns to the full player. */
      if (b.getAttribute('data-mact') === 'close') { state.autoMini = false; closeMini(); }
      else exitMini(true);
    });
    /* Ancestors with a filled transform animation (main page-in,
       dialog in) become the containing block for position:fixed,
       so the mini anchored to the page bottom, not the viewport
       corner. Tag them; CSS neutralises transform/animation
       while mini is on. No DOM move: iframes must not reload. */
    var anc = wrap.parentElement;
    while (anc) { anc.classList.add('atv-mini-ancestor'); anc = anc.parentElement; } /* include body+html */
    wrap.insertBefore(bar, wrap.firstChild);
    state.miniBar = bar;
    state.miniResize = buildMiniResize(wrap);
    wrap.appendChild(state.miniResize);

    wrap.classList.add('atv-mini');
    try {
      var savedW = parseFloat(localStorage.getItem('atv-mini-w') || '');
      if (savedW > 0) applyMiniWidth(savedW, false);
    } catch (e) {}
    document.body.classList.add('atv-mini-on');
    state.mini = true;
    syncMiniBtn();
  }
  function syncMiniBtn() {
    var on = document.body.classList.contains('atv-theater');
    var btns = document.querySelectorAll('.atv-toolbar [data-act], .player-bar [data-act]');
    for (var i = 0; i < btns.length; i++) {
      var act = btns[i].getAttribute('data-act');
      if (act === 'mini') { btns[i].classList.toggle('on', !!state.mini); btns[i].setAttribute('aria-pressed', state.mini ? 'true' : 'false'); }
      if (act === 'theater') { btns[i].classList.toggle('on', on); btns[i].setAttribute('aria-pressed', on ? 'true' : 'false'); }
    }
  }
  function exitMini(scrollBack) {
    var wrap = state.wrap;
    if (!wrap || !state.mini) return;
    wrap.classList.remove('atv-mini');
    document.body.classList.remove('atv-mini-on');
    document.body.classList.remove('atv-mini-resizing');
    /* clear corner-resize inline width or the full player stays shrunk */
    wrap.style.removeProperty('width');
    wrap.style.removeProperty('max-width');
    if (state.miniResize) { state.miniResize.remove(); state.miniResize = null; }
    var ancs = document.querySelectorAll('.atv-mini-ancestor');
    for (var i = 0; i < ancs.length; i++) ancs[i].classList.remove('atv-mini-ancestor');
    if (state.miniBar) { state.miniBar.remove(); state.miniBar = null; }
    if (state.spacer) { state.spacer.remove(); state.spacer = null; }
    if (state.miniHost) { state.miniHost.remove(); state.miniHost = null; }
    state.mini = false; state.manualMini = false; state.persisted = false;
    syncMiniBtn();
    if (scrollBack) scrollWrapIntoView(wrap);
  }
  /* ---------- mini persistence across dialog close (19 Dec) ----------
     Closing the Movies/Serials dialog used to kill the mini:
     closeDetail/closeShow stop the player and wipe the wrap.
     Those page handlers now ask __atvMiniPersistOnClose() first;
     when a mini is floating in the dialog we move the SAME wrap
     node into a body-level host (a <video> keeps playing across
     the move; an embed iframe reloads once, unavoidable on
     reparent) and the page skips its stop/wipe, closing only
     the dialog UI. ✕ on the persisted mini stops playback and
     returns the wrap home; reopening the dialog restores it. */
  function dialogEl() {
    return document.getElementById('detail-wrap') ||
           document.getElementById('showView');
  }
  function homeFallback() {
    return document.getElementById('detail-wrap') ||
           document.getElementById('showSheet') ||
           document.body;
  }
  function persistMini() {
    var wrap = state.wrap;
    if (!wrap || !state.mini || state.persisted) return !!state.persisted;
    state.homeParent = wrap.parentNode;
    var host = document.createElement('div');
    host.id = 'atv-mini-host';
    document.body.appendChild(host);
    host.appendChild(wrap); /* move, never clone: playback node survives */
    state.miniHost = host;
    state.persisted = true;
    /* No dialog to go back to: hide ⤢, keep title + resize + ✕. */
    if (state.miniBar) {
      var back = state.miniBar.querySelector('[data-mact="back"]');
      if (back) back.style.display = 'none';
    }
    if (state.toolbar) state.toolbar.style.display = 'none';
    return true;
  }
  window.__atvMiniPersistOnClose = function () {
    try {
      if (state.persisted) return true;
      if (state.mini && state.wrap && inDialog(state.wrap)) return persistMini();
    } catch (e) {}
    return false;
  };
  window.__atvMiniPersisted = function () { return !!state.persisted; };
  function returnWrapHome(wrap) {
    var home = (state.homeParent && state.homeParent.isConnected)
      ? state.homeParent : homeFallback();
    try {
      /* Serials player lives above the show header in the sheet;
         appending would bury it under the episode list. */
      var head = home.id === 'showSheet' ? document.getElementById('showHeader') : null;
      if (head && head.parentNode === home) home.insertBefore(wrap, head);
      else home.appendChild(wrap);
    } catch (e) {}
  }
  function stopMedia() {
    var wrap = state.wrap;
    if (!wrap) return;
    try { if (typeof window.stopWatchPlayer === 'function') window.stopWatchPlayer(); } catch (e) {}
    var vids = wrap.querySelectorAll('video');
    for (var i = 0; i < vids.length; i++) {
      try { vids[i].pause(); vids[i].removeAttribute('src'); vids[i].load(); } catch (e) {}
    }
    var frames = wrap.querySelectorAll('iframe');
    for (var j = 0; j < frames.length; j++) {
      try { frames[j].contentWindow.location.replace('about:blank'); }
      catch (e) { try { frames[j].removeAttribute('src'); } catch (e2) {} }
    }
  }
  function closeMini() {
    var wrap = state.wrap;
    stopMedia();
    if (state.persisted && wrap) {
      /* Return the (now stopped) wrap home so the next open
         finds it where the page expects, then drop mini state. */
      returnWrapHome(wrap);
      wrap.classList.remove('show');
      wrap.classList.remove('open');
      exitMini(false);
    } else {
      exitMini(true);
    }
  }
  /* The page replaced the player under a persisted mini (new
     title opened: wrap moved into the dialog and/or wiped), or
     the dialog reopened around it. Drop mini state cleanly so
     the new/full player shows normally. */
  function reconcilePersisted() {
    if (!state.persisted || !state.wrap) return;
    var wrap = state.wrap;
    var replaced = !state.miniBar || !state.miniBar.isConnected ||
                   (state.miniHost && wrap.parentNode !== state.miniHost);
    var dlg = dialogEl();
    var reopened = !replaced && dlg && dlg.classList.contains('open');
    if (!replaced && !reopened) return;
    if (reopened) returnWrapHome(wrap);
    exitMini(false);
  }
  function outOfView(el) {
    if (!el) return false;
    var r = el.getBoundingClientRect();
    return r.bottom < 60 || r.top > (window.innerHeight || 0);
  }

  /* ---------- main tick: keep toolbar + mini in sync ---------- */
  function tick() {
    try {
      if (!state.wrap) {
        state.wrap = findWrap();
        if (state.wrap && pageName() !== 'movies.html') state.toolbar = buildToolbar(state.wrap);
        if (!state.wrap) return;
      }
      reconcilePersisted();
      syncToolbar();
      markLiveMedia();
      hookVideos();
      var active = isActive(state.wrap);
      syncMiniBtn();
      if (state.mini) {
        if (state.persisted) {
          if (state.miniBar) state.miniBar.querySelector('.atv-mini-title').textContent = playerTitle();
        }
        else if (!isShown(state.wrap) && !state.manualMini) exitMini(false);
        else if (!state.manualMini && (!active || !outOfView(state.spacer))) exitMini(false);
        else if (state.miniBar) state.miniBar.querySelector('.atv-mini-title').textContent = playerTitle();
      } else if (active && state.autoMini && !inDialog(state.wrap) && outOfView(state.wrap)
                 && !document.fullscreenElement && !document.body.classList.contains('atv-theater')) {
        enterMini();
      }
    } catch (e) {}
  }

  /* ---------- volume memory ---------- */
  function loadVol() {
    try { return JSON.parse(localStorage.getItem('atv-vol') || 'null'); } catch (e) { return null; }
  }
  function saveVol(v) {
    try { localStorage.setItem('atv-vol', JSON.stringify({ v: v.volume, m: v.muted })); } catch (e) {}
  }
  function hookVideos() {
    var vids = document.querySelectorAll('video');
    for (var i = 0; i < vids.length; i++) {
      (function (v) {
        if (v.dataset.atvHooked) return;
        v.dataset.atvHooked = '1';
        v.addEventListener('loadedmetadata', function () {
          var saved = loadVol();
          if (saved) { try { v.volume = saved.v; v.muted = !!saved.m; } catch (e) {} }
        });
        v.addEventListener('volumechange', function () { saveVol(v); });
        attachSeekGestures(v);
      })(vids[i]);
    }
  }

  /* ---------- seek gestures: double-click / double-tap ---------- */
  function seekFlash(v, text, leftSide) {
    try {
      var host = v.parentElement;
      if (!host) return;
      if (getComputedStyle(host).position === 'static') host.style.position = 'relative';
      var f = document.createElement('div');
      f.className = 'atv-seekflash';
      f.textContent = text;
      if (leftSide) f.style.left = '12%'; else f.style.right = '12%';
      host.appendChild(f);
      requestAnimationFrame(function () { f.classList.add('show'); });
      setTimeout(function () { f.classList.remove('show'); setTimeout(function () { f.remove(); }, 300); }, 450);
    } catch (e) {}
  }
  function seekBy(v, secs) {
    try {
      v.currentTime = Math.max(0, Math.min((v.duration || 0) || 1e9, v.currentTime + secs));
      seekFlash(v, (secs > 0 ? '⏩ +' : '⏪ ') + Math.abs(secs) + 's', secs < 0);
    } catch (e) {}
  }
  function attachSeekGestures(v) {
    v.addEventListener('dblclick', function (e) {
      var r = v.getBoundingClientRect();
      seekBy(v, (e.clientX - r.left) < r.width / 2 ? -10 : 10);
    });
    var lastTap = 0, lastX = 0;
    v.addEventListener('touchend', function (e) {
      var now = Date.now();
      var t = e.changedTouches && e.changedTouches[0];
      if (!t) return;
      if (now - lastTap < 320) {
        var r = v.getBoundingClientRect();
        seekBy(v, (t.clientX - r.left) < r.width / 2 ? -10 : 10);
        lastTap = 0;
      } else { lastTap = now; lastX = t.clientX; }
    }, { passive: true });
  }

  /* ---------- keyboard shortcuts ---------- */
  document.addEventListener('keydown', function (e) {
    try {
      var t = e.target;
      if (!t) return;
      var tag = (t.tagName || '').toLowerCase();
      if (tag === 'input' || tag === 'textarea' || tag === 'select' || t.isContentEditable) return;
      var v = mainVideo();
      if (!v || !isShown(v)) return;
      var key = e.key;
      var toggle = function () { if (v.paused) { v.play(); toast('▶ Playing'); } else { v.pause(); toast('⏸ Paused'); } };
      if (key === 'k' || key === 'K') { toggle(); }
      else if (key === ' ') {
        var ae = document.activeElement;
        if (ae && ((ae.tagName || '').toLowerCase() === 'button' || (ae.tagName || '').toLowerCase() === 'a')) return;
        e.preventDefault(); toggle();
      }
      else if (key === 'f' || key === 'F') doFullscreen();
      else if (key === 'm' || key === 'M') { v.muted = !v.muted; toast(v.muted ? '🔇 Muted' : '🔊 Sound on'); }
      else if (key === 'j' || key === 'J') seekBy(v, -10);
      else if (key === 'l' || key === 'L') seekBy(v, 10);
      else if (key === 'ArrowLeft') { e.preventDefault(); seekBy(v, -10); }
      else if (key === 'ArrowRight') { e.preventDefault(); seekBy(v, 10); }
      else if (key === 'ArrowUp') { e.preventDefault(); v.volume = Math.min(1, v.volume + 0.1); toast('🔊 ' + Math.round(v.volume * 100) + '%'); }
      else if (key === 'ArrowDown') { e.preventDefault(); v.volume = Math.max(0, v.volume - 0.1); toast('🔉 ' + Math.round(v.volume * 100) + '%'); }
      else if (key === 'p' || key === 'P') doPiP();
      else if (/^[0-9]$/.test(key) && isFinite(v.duration) && v.duration > 0) {
        v.currentTime = v.duration * (parseInt(key, 10) / 10);
        toast('⏱ ' + key + '0%');
      }
    } catch (err) {}
  });

  /* ---------- chrome: header shadow + back-to-top ---------- */
  function initChrome() {
    var top = document.createElement('button');
    top.type = 'button';
    top.className = 'atv-top';
    top.title = 'Back to top';
    top.textContent = '↑';
    top.addEventListener('click', function () { window.scrollTo({ top: 0, behavior: 'smooth' }); });
    document.body.appendChild(top);
    var header = $('header');
    var scrollQueued = false;
    window.addEventListener('scroll', function () {
      if (scrollQueued) return;
      scrollQueued = true;
      requestAnimationFrame(function () {
        scrollQueued = false;
        var y = window.scrollY || 0;
        top.classList.toggle('show', y > 700);
        if (header) header.classList.toggle('atv-scrolled', y > 10);
      });
    }, { passive: true });
  }

  /* ---------- go ---------- */
  function init() {
    try { initChrome(); } catch (e) {}
    state.wrap = findWrap();
    if (state.wrap && pageName() !== 'movies.html') { try { state.toolbar = buildToolbar(state.wrap); } catch (e) {} }
    state.tickTimer = setInterval(function(){ if(!document.hidden) tick(); }, 1000);
    try { var tickQueued=false;
      new MutationObserver(function(){
        if(tickQueued) return; tickQueued=true;
        setTimeout(function(){ tickQueued=false; if(!document.hidden) tick(); }, 250);
      }).observe(document.body,{childList:true,subtree:true}); } catch(e) {}
    tick();
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
  else init();
})();

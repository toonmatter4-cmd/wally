(function () {
  'use strict';

  var tauri = window.__TAURI__;
  var invoke = tauri.core.invoke;
  var listen = tauri.event.listen;
  var appWindow = tauri.window.getCurrentWindow();
  var toPhysicalRects = window.WallyGeometry.toPhysicalRects;

  var dragRow = document.getElementById('drag-row');
  var closeBtn = document.getElementById('close-btn');
  var testInput = document.getElementById('test-input');
  var protectBadge = document.getElementById('protect-badge');
  var diagFlags = document.getElementById('diag-flags');
  var diagGeom = document.getElementById('diag-geom');
  var diagError = document.getElementById('diag-error');

  var textInputActive = false;
  var endingByKey = false;
  var lastDpr = window.devicePixelRatio || 1;

  function collectInteractiveRects() {
    var nodes = document.querySelectorAll('[data-interactive="true"]');
    var domRects = [];
    for (var i = 0; i < nodes.length; i++) {
      domRects.push(nodes[i].getBoundingClientRect());
    }
    return toPhysicalRects(domRects, window.devicePixelRatio || 1);
  }

  function pushInteractiveRects() {
    invoke('set_interactive_rects', { rects: collectInteractiveRects() }).catch(function () {});
  }

  // Drag window by the top row (ignoring clicks on Close or the text box).
  dragRow.addEventListener('mousedown', function (e) {
    if (e.button !== 0) return;
    if (e.target.closest('button, input')) return;
    appWindow.startDragging().catch(function () {});
  });

  closeBtn.addEventListener('click', function () {
    invoke('close_app').catch(function () {});
  });

  // Resize from all 8 edges and corners.
  var resizeHandles = document.querySelectorAll('[data-resize]');
  for (var i = 0; i < resizeHandles.length; i++) {
    resizeHandles[i].addEventListener('mousedown', function (e) {
      if (e.button !== 0) return;
      var dir = e.currentTarget.getAttribute('data-resize');
      if (dir) {
        appWindow.startResizeDragging(dir).catch(function () {});
      }
    });
  }

  // Test text box focus handling:
  // - Clicking takes focus temporarily (WS_EX_NOACTIVATE off, WS_EX_TOOLWINDOW kept ON).
  // - Enter or Esc returns focus to the previous app.
  // - Clicking another window leaves focus there and only turns WS_EX_NOACTIVATE back on.
  function startTextInput() {
    if (textInputActive) return;
    textInputActive = true;
    invoke('begin_text_input_cmd')
      .then(function () {
        if (textInputActive) {
          testInput.focus();
        }
      })
      .catch(function () {
        textInputActive = false;
      });
  }

  function stopTextInput(restoreFocus) {
    if (!textInputActive) return;
    textInputActive = false;
    invoke('end_text_input_cmd', { restoreFocus: !!restoreFocus }).catch(function () {});
  }

  testInput.addEventListener('mousedown', function (e) {
    if (e.button !== 0) return;
    startTextInput();
  });

  testInput.addEventListener('keydown', function (e) {
    if (e.key === 'Enter' || e.key === 'Escape') {
      e.preventDefault();
      endingByKey = true;
      testInput.blur();
      stopTextInput(true);
      setTimeout(function () {
        endingByKey = false;
      }, 0);
    }
  });

  testInput.addEventListener('blur', function () {
    if (endingByKey) return;
    stopTextInput(false);
  });

  window.addEventListener('blur', function () {
    if (endingByKey) return;
    if (document.activeElement === testInput) {
      testInput.blur();
    }
    stopTextInput(false);
  });

  listen('text_input_ended', function () {
    textInputActive = false;
    if (document.activeElement === testInput) {
      endingByKey = true;
      testInput.blur();
      setTimeout(function () {
        endingByKey = false;
      }, 0);
    }
  }).catch(function () {});

  function renderDiag(d) {
    if (!d) return;
    if (d.protected && d.affinity === 17) {
      protectBadge.textContent = 'HIDDEN';
      protectBadge.className = 'badge badge-ok';
    } else {
      protectBadge.textContent = 'EXPOSED (' + d.affinity + ')';
      protectBadge.className = 'badge badge-err';
    }

    var focusText = d.textInputActive ? 'typing' : d.noActivate ? 'no-focus' : 'FOCUS!';
    var tabText = d.toolWindow ? 'no-AltTab' : 'ALTTAB!';
    var hitText = d.ignoring ? 'pass' : 'hit';
    diagFlags.textContent = 'aff=' + d.affinity + ' · ' + focusText + ' · ' + tabText + ' · ' + hitText;

    var w = d.outerSize ? d.outerSize[0] : 0;
    var h = d.outerSize ? d.outerSize[1] : 0;
    var pct = Math.round((d.scaleFactor || 1) * 100);
    var gapText = d.seeThroughGap ? 'gap=ok' : 'gap=no';
    diagGeom.textContent = w + '×' + h + 'px · ' + pct + '% · ' + gapText;

    if (d.error) {
      diagError.hidden = false;
      diagError.textContent = d.error;
    } else {
      diagError.hidden = true;
      diagError.textContent = '';
    }

    var curDpr = window.devicePixelRatio || 1;
    if (curDpr !== lastDpr) {
      lastDpr = curDpr;
      pushInteractiveRects();
    }
  }

  listen('diag', function (event) {
    renderDiag(event.payload);
  }).catch(function () {});

  var resizeObserver = new ResizeObserver(function () {
    pushInteractiveRects();
  });
  resizeObserver.observe(document.documentElement);
  resizeObserver.observe(document.getElementById('topbar'));

  window.addEventListener('resize', pushInteractiveRects);
  window.addEventListener('load', function () {
    pushInteractiveRects();
    invoke('get_diag').then(renderDiag).catch(function () {});
  });
  pushInteractiveRects();
})();

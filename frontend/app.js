(function () {
  'use strict';

  var tauri = window.__TAURI__;
  var invoke = tauri.core.invoke;
  var listen = tauri.event.listen;
  var appWindow = tauri.window.getCurrentWindow();
  var toPhysicalRects = window.WallyGeometry.toPhysicalRects;
  var layout = window.WallyLayout;

  var frame = document.getElementById('frame');
  var topbar = document.getElementById('topbar');
  var dragRow = document.getElementById('drag-row');
  var tabPhoneBtn = document.getElementById('tab-phone');
  var tabAiBtn = document.getElementById('tab-ai');
  var panicBtn = document.getElementById('panic-btn');
  var lookToggleBtn = document.getElementById('look-toggle-btn');
  var displayMenuBtn = document.getElementById('display-menu-btn');
  var collapseBtn = document.getElementById('collapse-btn');
  var settingsBtn = document.getElementById('settings-btn');
  var hideBtn = document.getElementById('hide-btn');
  var displayPanel = document.getElementById('display-panel');
  var modeSeethroughBtn = document.getElementById('mode-seethrough');
  var modeSolidBtn = document.getElementById('mode-solid');
  var opacitySlider = document.getElementById('opacity-slider');
  var opacityVal = document.getElementById('opacity-val');
  var opacityHint = document.getElementById('opacity-hint');
  var textSizeSlider = document.getElementById('text-size-slider');
  var textSizeVal = document.getElementById('text-size-val');
  var sideLeftBtn = document.getElementById('side-left');
  var sideRightBtn = document.getElementById('side-right');
  var sidebar = document.getElementById('sidebar');
  var testInputWrap = document.getElementById('test-input-wrap');
  var testInput = document.getElementById('test-input');
  var tabPlaceholder = document.getElementById('tab-placeholder');
  var noticeBox = document.getElementById('notice-box');
  var hotkeyWarning = document.getElementById('hotkey-warning');
  var diagFlags = document.getElementById('diag-flags');
  var diagGeom = document.getElementById('diag-geom');
  var diagError = document.getElementById('diag-error');
  var pill = document.getElementById('pill');
  var pillTab = document.getElementById('pill-tab');
  var expandBtn = document.getElementById('expand-btn');
  var pillPanicBtn = document.getElementById('pill-panic-btn');

  var settings = {
    activeTab: 'ai',
    look: { mode: 'seethrough', opacityPercent: 88, textSizePercent: 100 },
    sideBar: { side: 'right', aiButtons: [], phoneButtons: [] }
  };
  var collapsed = false;
  var displayOpen = false;
  var hoverTopBar = false;
  var textInputActive = false;
  var endingByKey = false;
  var noticeTimer = null;
  var lastDpr = window.devicePixelRatio || 1;

  function showNotice(text) {
    if (!text) {
      noticeBox.hidden = true;
      noticeBox.textContent = '';
      pillTab.textContent = settings.activeTab === 'phone' ? 'Phone' : 'AI';
      return;
    }
    noticeBox.textContent = text;
    noticeBox.hidden = false;
    if (collapsed) {
      pillTab.textContent = text.indexOf('Step 5') !== -1 ? 'Step 5' : 'Note';
    }
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(function () {
      noticeBox.hidden = true;
      noticeBox.textContent = '';
      pillTab.textContent = settings.activeTab === 'phone' ? 'Phone' : 'AI';
    }, 3200);
  }

  function isVisibleElement(el) {
    if (!el || el.hidden) return false;
    var r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  }

  function collectInteractiveRects() {
    if (collapsed) {
      var pillRect = pill.getBoundingClientRect();
      return toPhysicalRects([pillRect], window.devicePixelRatio || 1);
    }
    var nodes = document.querySelectorAll('#frame [data-interactive="true"]');
    var domRects = [];
    for (var i = 0; i < nodes.length; i++) {
      if (isVisibleElement(nodes[i])) {
        domRects.push(nodes[i].getBoundingClientRect());
      }
    }
    return toPhysicalRects(domRects, window.devicePixelRatio || 1);
  }

  function pushInteractiveRects() {
    invoke('set_interactive_rects', { rects: collectInteractiveRects() }).catch(function () {});
  }

  function syncTopBarExpanded() {
    topbar.classList.toggle('expanded', hoverTopBar || displayOpen);
    pushInteractiveRects();
  }

  function setDisplayPanelOpen(open) {
    displayOpen = !!open;
    displayPanel.hidden = !displayOpen;
    syncTopBarExpanded();
  }

  function applyLook() {
    var mode = settings.look.mode === 'solid' ? 'solid' : 'seethrough';
    var opacity = Math.max(20, Math.min(100, settings.look.opacityPercent || 88));
    var textSize = Math.max(85, Math.min(135, settings.look.textSizePercent || 100));

    var alpha = mode === 'solid' ? 1 : opacity / 100;
    document.documentElement.style.setProperty('--surface-alpha', String(alpha));
    document.documentElement.style.setProperty('--text-scale', String(textSize / 100));

    lookToggleBtn.textContent = mode === 'solid' ? 'Solid' : 'See-thru';
    modeSeethroughBtn.classList.toggle('active', mode === 'seethrough');
    modeSolidBtn.classList.toggle('active', mode === 'solid');
    opacitySlider.value = String(opacity);
    opacitySlider.disabled = mode === 'solid';
    opacityVal.textContent = opacity + '%';
    opacityHint.hidden = mode !== 'solid';
    textSizeSlider.value = String(textSize);
    textSizeVal.textContent = textSize + '%';
  }

  function applySideBarSide() {
    var side = settings.sideBar.side === 'left' ? 'left' : 'right';
    frame.classList.toggle('side-left', side === 'left');
    frame.classList.toggle('side-right', side === 'right');
    sideLeftBtn.classList.toggle('active', side === 'left');
    sideRightBtn.classList.toggle('active', side === 'right');
  }

  function renderSideBar() {
    var tab = settings.activeTab === 'phone' ? 'phone' : 'ai';
    var configured = tab === 'phone' ? settings.sideBar.phoneButtons : settings.sideBar.aiButtons;
    var buttons = layout.resolveButtons(tab, configured, false);
    sidebar.innerHTML = '';
    for (var i = 0; i < buttons.length; i++) {
      (function (btnDef) {
        var el = document.createElement('button');
        el.type = 'button';
        el.className = 'side-btn';
        el.textContent = btnDef.label;
        el.addEventListener('click', function () {
          showNotice(btnDef.note);
        });
        sidebar.appendChild(el);
      })(buttons[i]);
    }
    pushInteractiveRects();
  }

  function applyShellState() {
    var tab = settings.activeTab === 'phone' ? 'phone' : 'ai';
    frame.hidden = collapsed;
    pill.hidden = !collapsed;
    pillTab.textContent = tab === 'phone' ? 'Phone' : 'AI';
    tabPhoneBtn.classList.toggle('active', tab === 'phone');
    tabAiBtn.classList.toggle('active', tab === 'ai');
    testInputWrap.hidden = tab !== 'ai';
    tabPlaceholder.textContent = tab === 'phone' ? 'Phone click-through area' : 'AI click-through area';
    if (collapsed) {
      setDisplayPanelOpen(false);
    }
    renderSideBar();
    pushInteractiveRects();
  }

  function saveLook() {
    invoke('update_look_cmd', { look: settings.look })
      .then(function (updated) {
        if (updated) settings = updated;
      })
      .catch(function () {});
  }

  // Hover expand/shrink for the top bar only (side bar never shrinks)
  topbar.addEventListener('mouseenter', function () {
    hoverTopBar = true;
    syncTopBarExpanded();
  });
  topbar.addEventListener('mouseleave', function () {
    hoverTopBar = false;
    syncTopBarExpanded();
  });

  // Drag window by top bar main row (ignoring interactive buttons)
  dragRow.addEventListener('mousedown', function (e) {
    if (e.button !== 0) return;
    if (e.target.closest('button, input')) return;
    appWindow.startDragging().catch(function () {});
  });

  // Drag collapsed pill anywhere on the pill except buttons
  pill.addEventListener('mousedown', function (e) {
    if (e.button !== 0) return;
    if (e.target.closest('button')) return;
    appWindow.startDragging().catch(function () {});
  });

  // Tabs
  tabPhoneBtn.addEventListener('click', function () {
    setDisplayPanelOpen(false);
    if (settings.activeTab === 'phone') return;
    settings.activeTab = 'phone';
    applyShellState();
    invoke('switch_tab_cmd', { tab: 'phone' }).catch(function () {});
  });

  tabAiBtn.addEventListener('click', function () {
    setDisplayPanelOpen(false);
    if (settings.activeTab === 'ai') return;
    settings.activeTab = 'ai';
    applyShellState();
    invoke('switch_tab_cmd', { tab: 'ai' }).catch(function () {});
  });

  // Top bar actions
  lookToggleBtn.addEventListener('click', function () {
    settings.look.mode = settings.look.mode === 'solid' ? 'seethrough' : 'solid';
    applyLook();
    saveLook();
  });

  displayMenuBtn.addEventListener('click', function () {
    setDisplayPanelOpen(!displayOpen);
  });

  collapseBtn.addEventListener('click', function () {
    collapsed = true;
    applyShellState();
    invoke('set_collapsed_cmd', { collapsed: true }).catch(function () {});
  });

  expandBtn.addEventListener('click', function () {
    collapsed = false;
    applyShellState();
    invoke('set_collapsed_cmd', { collapsed: false }).catch(function () {});
  });

  settingsBtn.addEventListener('click', function () {
    setDisplayPanelOpen(false);
    showNotice('Settings arrives in Step 5.');
  });

  hideBtn.addEventListener('click', function () {
    setDisplayPanelOpen(false);
    invoke('hide_overlay_cmd').catch(function () {});
  });

  panicBtn.addEventListener('click', function () {
    invoke('panic_cmd').catch(function () {});
  });

  pillPanicBtn.addEventListener('click', function () {
    invoke('panic_cmd').catch(function () {});
  });

  // Display panel controls
  modeSeethroughBtn.addEventListener('click', function () {
    settings.look.mode = 'seethrough';
    applyLook();
    saveLook();
  });

  modeSolidBtn.addEventListener('click', function () {
    settings.look.mode = 'solid';
    applyLook();
    saveLook();
  });

  opacitySlider.addEventListener('input', function () {
    settings.look.opacityPercent = Number(opacitySlider.value) || 88;
    applyLook();
  });
  opacitySlider.addEventListener('change', saveLook);

  textSizeSlider.addEventListener('input', function () {
    settings.look.textSizePercent = Number(textSizeSlider.value) || 100;
    applyLook();
    pushInteractiveRects();
  });
  textSizeSlider.addEventListener('change', saveLook);

  sideLeftBtn.addEventListener('click', function () {
    settings.sideBar.side = 'left';
    applySideBarSide();
    pushInteractiveRects();
    invoke('set_side_bar_side_cmd', { side: 'left' }).catch(function () {});
  });

  sideRightBtn.addEventListener('click', function () {
    settings.sideBar.side = 'right';
    applySideBarSide();
    pushInteractiveRects();
    invoke('set_side_bar_side_cmd', { side: 'right' }).catch(function () {});
  });

  // Resize from all 8 edges and corners
  var resizeHandles = document.querySelectorAll('[data-resize]');
  for (var i = 0; i < resizeHandles.length; i++) {
    resizeHandles[i].addEventListener('mousedown', function (e) {
      if (e.button !== 0 || collapsed) return;
      var dir = e.currentTarget.getAttribute('data-resize');
      if (dir) {
        appWindow.startResizeDragging(dir).catch(function () {});
      }
    });
  }

  // Temporary test text box on AI tab (removed in Step 2)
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

  listen('shell_state', function (event) {
    var payload = event.payload || {};
    if (payload.activeTab) settings.activeTab = payload.activeTab;
    if (typeof payload.collapsed === 'boolean') collapsed = payload.collapsed;
    applyShellState();
  }).catch(function () {});

  listen('notice', function (event) {
    var payload = event.payload || {};
    if (payload.text) showNotice(payload.text);
  }).catch(function () {});

  listen('panic', function () {
    setDisplayPanelOpen(false);
    hoverTopBar = false;
    syncTopBarExpanded();
    showNotice('');
    testInput.value = '';
    if (document.activeElement === testInput) {
      endingByKey = true;
      testInput.blur();
      setTimeout(function () {
        endingByKey = false;
      }, 0);
    }
    textInputActive = false;
  }).catch(function () {});

  function renderDiag(d) {
    if (!d) return;
    var protectText = d.protected && d.affinity === 17 ? 'hidden' : 'EXPOSED(' + d.affinity + ')';
    var focusText = d.textInputActive ? 'typing' : d.noActivate ? 'no-focus' : 'FOCUS!';
    var tabText = d.toolWindow ? 'no-AltTab' : 'ALTTAB!';
    var hitText = d.ignoring ? 'pass' : 'hit';
    diagFlags.textContent = protectText + ' · ' + focusText + ' · ' + tabText + ' · ' + hitText;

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
  resizeObserver.observe(topbar);
  resizeObserver.observe(sidebar);

  window.addEventListener('resize', pushInteractiveRects);
  window.addEventListener('load', function () {
    invoke('get_settings')
      .then(function (s) {
        if (s) settings = s;
        applyLook();
        applySideBarSide();
        applyShellState();
      })
      .catch(function () {
        applyLook();
        applySideBarSide();
        applyShellState();
      });
    invoke('get_hotkey_warning')
      .then(function (w) {
        if (w) {
          hotkeyWarning.textContent = w;
          hotkeyWarning.hidden = false;
        }
      })
      .catch(function () {});
    invoke('get_diag').then(renderDiag).catch(function () {});
  });
})();

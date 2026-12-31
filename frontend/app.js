(function () {
  'use strict';

  var tauri = window.__TAURI__;
  var invoke = tauri.core.invoke;
  var listen = tauri.event.listen;
  var appWindow = tauri.window.getCurrentWindow();
  var toPhysicalRects = window.WallyGeometry.toPhysicalRects;
  var scrollbarStripRect = window.WallyGeometry.scrollbarStripRect;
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
  var aiPane = document.getElementById('ai-pane');
  var phonePane = document.getElementById('phone-pane');
  var questionInput = document.getElementById('question-input');
  var sendBtn = document.getElementById('send-btn');
  var noticeBox = document.getElementById('notice-box');
  var hotkeyWarning = document.getElementById('hotkey-warning');
  var aiError = document.getElementById('ai-error');
  var streamingCard = document.getElementById('streaming-card');
  var streamingStage = document.getElementById('streaming-stage');
  var streamingLabel = document.getElementById('streaming-label');
  var streamingBody = document.getElementById('streaming-body');
  var showHistoryBtn = document.getElementById('show-history-btn');
  var historyScroll = document.getElementById('history-scroll');
  var diagFlags = document.getElementById('diag-flags');
  var diagGeom = document.getElementById('diag-geom');
  var diagError = document.getElementById('diag-error');
  var pill = document.getElementById('pill');
  var pillTab = document.getElementById('pill-tab');
  var meetingDot = document.getElementById('meeting-dot');
  var meetingLabel = document.getElementById('meeting-label');
  var pillMeetingDot = document.getElementById('pill-meeting-dot');
  var pillMeetingLabel = document.getElementById('pill-meeting-label');
  var expandBtn = document.getElementById('expand-btn');
  var pillPanicBtn = document.getElementById('pill-panic-btn');

  var settings = {
    activeTab: 'ai',
    look: { mode: 'seethrough', opacityPercent: 88, textSizePercent: 100 },
    sideBar: { side: 'right', aiButtons: [], phoneButtons: [] }
  };
  var aiState = {
    busy: false,
    stage: 'idle',
    streamingText: '',
    streamingLabel: '',
    error: null,
    history: [],
    historyCollapsed: false,
    canRetry: false,
    followUpCount: 0
  };
  var meetingStatus = { state: 'off', bufferSec: 0, bufferCapSec: 45, level: 0 };
  var expandedHeard = {};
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
      pillTab.textContent = 'Note';
    }
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(function () {
      noticeBox.hidden = true;
      noticeBox.textContent = '';
      pillTab.textContent = settings.activeTab === 'phone' ? 'Phone' : 'AI';
    }, 3000);
  }

  function isVisibleElement(el) {
    if (!el || el.hidden) return false;
    var r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  }

  function collectInteractiveRects() {
    var dpr = window.devicePixelRatio || 1;
    if (collapsed) {
      return toPhysicalRects([pill.getBoundingClientRect()], dpr);
    }
    var domRects = [];
    var nodes = document.querySelectorAll('#frame [data-interactive="true"]');
    for (var i = 0; i < nodes.length; i++) {
      if (isVisibleElement(nodes[i])) {
        domRects.push(nodes[i].getBoundingClientRect());
      }
    }
    // Add narrow interactive scrollbar strip only when history actually overflows.
    if (settings.activeTab === 'ai' && isVisibleElement(historyScroll)) {
      var strip = scrollbarStripRect(
        historyScroll.getBoundingClientRect(),
        historyScroll.scrollHeight,
        historyScroll.clientHeight,
        12,
        'right'
      );
      if (strip) {
        domRects.push(strip);
      }
    }
    return toPhysicalRects(domRects, dpr);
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

  function handleSideButtonClick(btnDef) {
    if (btnDef.note) {
      showNotice(btnDef.note);
      return;
    }
    if (btnDef.id === 'meeting') {
      invoke('toggle_meeting_cmd').catch(function () {});
    } else if (btnDef.id === 'listen') {
      invoke('listen_cmd').catch(function () {});
    } else if (btnDef.id === 'see') {
      invoke('see_screen_cmd').catch(function () {});
    } else if (btnDef.id === 'retry') {
      invoke('retry_ai_cmd').catch(function () {});
    } else if (btnDef.id === 'cancel') {
      invoke('cancel_ai_cmd').catch(function () {});
    } else if (btnDef.id === 'clearHistory') {
      invoke('clear_history_cmd').catch(function () {});
    } else if (btnDef.id === 'newTopic') {
      invoke('new_topic_cmd').catch(function () {});
    }
  }

  function renderSideBar() {
    var tab = settings.activeTab === 'phone' ? 'phone' : 'ai';
    var configured = tab === 'phone' ? settings.sideBar.phoneButtons : settings.sideBar.aiButtons;
    var buttons = layout.resolveButtons(tab, configured, tab === 'ai' && aiState.busy);
    sidebar.innerHTML = '';
    for (var i = 0; i < buttons.length; i++) {
      (function (btnDef) {
        var el = document.createElement('button');
        el.type = 'button';
        var isMeetingOn = btnDef.id === 'meeting' && meetingStatus.state !== 'off';
        el.className =
          btnDef.id === 'cancel'
            ? 'side-btn side-btn-cancel'
            : isMeetingOn
            ? 'side-btn side-btn-meeting-on'
            : 'side-btn';
        el.textContent = btnDef.id === 'meeting' ? (isMeetingOn ? 'Meeting: On' : 'Meeting: Off') : btnDef.label;
        el.addEventListener('click', function () {
          handleSideButtonClick(btnDef);
        });
        sidebar.appendChild(el);
      })(buttons[i]);
    }
    pushInteractiveRects();
  }

  function copyViaRust(text, btnEl, defaultLabel) {
    invoke('copy_text_cmd', { text: text })
      .then(function () {
        btnEl.textContent = 'Copied';
        setTimeout(function () {
          btnEl.textContent = defaultLabel;
        }, 1200);
      })
      .catch(function (err) {
        showNotice(String(err || 'Could not copy.'));
      });
  }

  function renderAiState() {
    if (aiState.error) {
      aiError.hidden = false;
      aiError.textContent = aiState.error;
    } else {
      aiError.hidden = true;
      aiError.textContent = '';
    }

    if (aiState.busy) {
      streamingCard.hidden = false;
      var stageText =
        aiState.stage === 'capturing'
          ? 'Capturing screen…'
          : aiState.stage === 'transcribing'
          ? 'Transcribing…'
          : aiState.stage === 'searching'
          ? 'Searching web…'
          : aiState.stage === 'streaming'
          ? 'Answering…'
          : 'Thinking…';
      streamingStage.textContent = stageText;
      streamingLabel.textContent = aiState.streamingLabel || '';
      streamingBody.textContent = aiState.streamingText || '';
    } else {
      streamingCard.hidden = true;
      streamingBody.textContent = '';
    }

    if (aiState.historyCollapsed && aiState.history.length > 0) {
      showHistoryBtn.hidden = false;
      showHistoryBtn.textContent = 'Show history (' + aiState.history.length + ')';
      historyScroll.hidden = true;
    } else {
      showHistoryBtn.hidden = true;
      historyScroll.hidden = false;
    }

    historyScroll.innerHTML = '';
    if (!aiState.historyCollapsed) {
      for (var i = 0; i < aiState.history.length; i++) {
        (function (item) {
          var card = document.createElement('div');
          card.className = 'answer-card';

          var head = document.createElement('div');
          head.className = 'card-head';

          var tags = Array.isArray(item.tags) ? item.tags : [];
          var usedNoWeb = false;
          for (var t = 0; t < tags.length; t++) {
            var tagEl = document.createElement('span');
            if (tags[t] === 'no web') {
              usedNoWeb = true;
              tagEl.className = 'card-tag card-tag-warn';
            } else {
              tagEl.className = 'card-tag';
            }
            tagEl.textContent = tags[t];
            head.appendChild(tagEl);
          }

          var promptEl = document.createElement('span');
          promptEl.className = 'card-prompt';
          promptEl.textContent = item.promptLabel || '';
          head.appendChild(promptEl);

          var copyBtn = document.createElement('button');
          copyBtn.type = 'button';
          copyBtn.className = 'copy-btn';
          copyBtn.setAttribute('data-interactive', 'true');
          copyBtn.textContent = 'Copy';
          copyBtn.addEventListener('click', function () {
            copyViaRust(item.answer || '', copyBtn, 'Copy');
          });
          head.appendChild(copyBtn);
          card.appendChild(head);

          if (usedNoWeb) {
            var noWebNote = document.createElement('div');
            noWebNote.className = 'no-web-note';
            noWebNote.textContent = 'Web search was not used.';
            card.appendChild(noWebNote);
          }

          if (item.heard) {
            var heardWrap = document.createElement('div');
            heardWrap.className = 'heard-wrap';
            var isOpen = !!expandedHeard[item.id];
            var heardBtn = document.createElement('button');
            heardBtn.type = 'button';
            heardBtn.className = 'heard-toggle';
            heardBtn.setAttribute('data-interactive', 'true');
            heardBtn.textContent = isOpen ? 'Heard ▾' : 'Heard ▸';
            var heardText = document.createElement('div');
            heardText.className = 'heard-text';
            heardText.textContent = item.heard;
            heardText.hidden = !isOpen;
            heardBtn.addEventListener('click', function () {
              expandedHeard[item.id] = !expandedHeard[item.id];
              renderAiState();
            });
            heardWrap.appendChild(heardBtn);
            heardWrap.appendChild(heardText);
            card.appendChild(heardWrap);
          }

          var bodyEl = document.createElement('div');
          bodyEl.className = 'card-body';
          bodyEl.textContent = item.answer || '';
          card.appendChild(bodyEl);

          var sources = Array.isArray(item.sources) ? item.sources : [];
          if (sources.length > 0) {
            var srcList = document.createElement('div');
            srcList.className = 'sources-list';
            for (var s = 0; s < sources.length; s++) {
              (function (url) {
                var row = document.createElement('div');
                row.className = 'source-row';
                var addr = document.createElement('span');
                addr.className = 'source-url';
                addr.textContent = url;
                row.appendChild(addr);

                var copyLinkBtn = document.createElement('button');
                copyLinkBtn.type = 'button';
                copyLinkBtn.className = 'copy-btn';
                copyLinkBtn.setAttribute('data-interactive', 'true');
                copyLinkBtn.textContent = 'Copy link';
                copyLinkBtn.addEventListener('click', function () {
                  copyViaRust(url, copyLinkBtn, 'Copy link');
                });
                row.appendChild(copyLinkBtn);
                srcList.appendChild(row);
              })(sources[s]);
            }
            card.appendChild(srcList);
          }

          historyScroll.appendChild(card);
        })(aiState.history[i]);
      }
    }

    renderSideBar();
    pushInteractiveRects();
  }

  function applyShellState() {
    var tab = settings.activeTab === 'phone' ? 'phone' : 'ai';
    frame.hidden = collapsed;
    pill.hidden = !collapsed;
    pillTab.textContent = tab === 'phone' ? 'Phone' : 'AI';
    tabPhoneBtn.classList.toggle('active', tab === 'phone');
    tabAiBtn.classList.toggle('active', tab === 'ai');
    aiPane.hidden = tab !== 'ai';
    phonePane.hidden = tab !== 'phone';
    if (collapsed) {
      setDisplayPanelOpen(false);
    }
    renderAiState();
  }

  function saveLook() {
    invoke('update_look_cmd', { look: settings.look })
      .then(function (updated) {
        if (updated) settings = updated;
      })
      .catch(function () {});
  }

  topbar.addEventListener('mouseenter', function () {
    hoverTopBar = true;
    syncTopBarExpanded();
  });
  topbar.addEventListener('mouseleave', function () {
    hoverTopBar = false;
    syncTopBarExpanded();
  });

  dragRow.addEventListener('mousedown', function (e) {
    if (e.button !== 0 || e.target.closest('button, input')) return;
    appWindow.startDragging().catch(function () {});
  });

  pill.addEventListener('mousedown', function (e) {
    if (e.button !== 0 || e.target.closest('button')) return;
    appWindow.startDragging().catch(function () {});
  });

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
    invoke('toggle_settings_cmd').catch(function () {});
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

  showHistoryBtn.addEventListener('click', function () {
    invoke('show_history_cmd').catch(function () {});
  });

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

  var resizeHandles = document.querySelectorAll('[data-resize]');
  for (var i = 0; i < resizeHandles.length; i++) {
    resizeHandles[i].addEventListener('mousedown', function (e) {
      if (e.button !== 0 || collapsed) return;
      var dir = e.currentTarget.getAttribute('data-resize');
      if (dir) appWindow.startResizeDragging(dir).catch(function () {});
    });
  }

  // Question box focus & send flow (single-line)
  function startTextInput() {
    if (textInputActive) return;
    textInputActive = true;
    invoke('begin_text_input_cmd')
      .then(function () {
        if (textInputActive) questionInput.focus();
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

  function submitQuestion() {
    var q = (questionInput.value || '').trim();
    if (textInputActive) {
      endingByKey = true;
      questionInput.blur();
      stopTextInput(true);
      setTimeout(function () {
        endingByKey = false;
      }, 0);
    }
    if (!q) {
      showNotice('Type a question first.');
      return;
    }
    questionInput.value = '';
    invoke('ask_question_cmd', { question: q }).catch(function () {});
  }

  questionInput.addEventListener('mousedown', function (e) {
    if (e.button !== 0) return;
    startTextInput();
  });

  questionInput.addEventListener('keydown', function (e) {
    if (e.key === 'Enter') {
      e.preventDefault();
      submitQuestion();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      endingByKey = true;
      questionInput.blur();
      stopTextInput(true);
      setTimeout(function () {
        endingByKey = false;
      }, 0);
    }
  });

  sendBtn.addEventListener('click', function () {
    submitQuestion();
  });

  questionInput.addEventListener('blur', function () {
    if (endingByKey) return;
    stopTextInput(false);
  });

  window.addEventListener('blur', function () {
    if (endingByKey) return;
    if (document.activeElement === questionInput) questionInput.blur();
    stopTextInput(false);
  });

  listen('text_input_ended', function () {
    textInputActive = false;
    if (document.activeElement === questionInput) {
      endingByKey = true;
      questionInput.blur();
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

  listen('settings_changed', function (event) {
    if (event.payload) {
      settings = event.payload;
      applyLook();
      applySideBarSide();
      applyShellState();
    }
  }).catch(function () {});

  listen('ai_state', function (event) {
    if (event.payload) {
      aiState = event.payload;
      renderAiState();
    }
  }).catch(function () {});

  listen('notice', function (event) {
    var payload = event.payload || {};
    if (payload.text) showNotice(payload.text);
  }).catch(function () {});

  function renderMeetingStatus() {
    var st = meetingStatus || { state: 'off', bufferSec: 0 };
    var dotClass = 'meeting-dot';
    var label = 'Off';
    if (st.state === 'capturing') {
      dotClass = 'meeting-dot live';
      label = 'Live ' + (st.bufferSec || 0) + 's';
    } else if (st.state === 'starting') {
      dotClass = 'meeting-dot starting';
      label = 'Starting…';
    } else if (st.state === 'recovering') {
      dotClass = 'meeting-dot starting';
      label = 'Reconnecting…';
    } else if (st.state === 'device_lost') {
      dotClass = 'meeting-dot lost';
      label = 'Lost';
    }
    meetingDot.className = dotClass;
    meetingLabel.textContent = label;
    pillMeetingDot.className = dotClass;
    pillMeetingLabel.textContent = label;
    renderSideBar();
  }

  listen('meeting_status', function (event) {
    if (event.payload) {
      meetingStatus = event.payload;
      renderMeetingStatus();
    }
  }).catch(function () {});

  listen('panic', function () {
    expandedHeard = {};
    meetingStatus = { state: 'off', bufferSec: 0, bufferCapSec: 45, level: 0 };
    renderMeetingStatus();
    setDisplayPanelOpen(false);
    hoverTopBar = false;
    syncTopBarExpanded();
    showNotice('');
    questionInput.value = '';
    if (document.activeElement === questionInput) {
      endingByKey = true;
      questionInput.blur();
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

  historyScroll.addEventListener('scroll', pushInteractiveRects);

  var resizeObserver = new ResizeObserver(function () {
    pushInteractiveRects();
  });
  resizeObserver.observe(document.documentElement);
  resizeObserver.observe(topbar);
  resizeObserver.observe(sidebar);
  resizeObserver.observe(historyScroll);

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
    invoke('get_ai_state')
      .then(function (st) {
        if (st) {
          aiState = st;
          renderAiState();
        }
      })
      .catch(function () {});
    invoke('get_meeting_status')
      .then(function (ms) {
        if (ms) {
          meetingStatus = ms;
          renderMeetingStatus();
        }
      })
      .catch(function () {});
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

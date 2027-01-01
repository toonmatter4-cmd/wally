(function () {
  'use strict';

  var tauri = window.__TAURI__;
  var invoke = tauri.core.invoke;
  var listen = tauri.event.listen;
  var appWindow = tauri.window.getCurrentWindow();

  // Frameless glass window dragging & close buttons
  var dragNav = document.getElementById('settings-drag-nav');
  var dragTop = document.getElementById('settings-drag-top');
  var closeDot = document.getElementById('settings-close-dot');
  var closeBtn = document.getElementById('settings-close-btn');
  function hideSelf() {
    invoke('hide_settings_cmd').catch(function () {});
  }
  closeDot.addEventListener('click', hideSelf);
  closeBtn.addEventListener('click', hideSelf);
  dragNav.addEventListener('mousedown', function (e) {
    if (e.button !== 0 || e.target.closest('button, input')) return;
    appWindow.startDragging().catch(function () {});
  });
  dragTop.addEventListener('mousedown', function (e) {
    if (e.button !== 0 || e.target.closest('button, input')) return;
    appWindow.startDragging().catch(function () {});
  });

  function applySettingsGlass(mode, opacityPct) {
    var alpha = mode === 'solid' ? 1 : Math.max(0.28, Math.min(1, (opacityPct || 72) / 100));
    var navAlpha = mode === 'solid' ? 0.96 : Math.max(0.32, Math.min(0.9, alpha - 0.14));
    document.documentElement.style.setProperty('--settings-alpha', String(alpha));
    document.documentElement.style.setProperty('--nav-alpha', String(navAlpha));
  }

  // Navigation
  var navItems = document.querySelectorAll('.nav-item[data-page]');
  var pages = document.querySelectorAll('.page[data-page-panel]');
  for (var n = 0; n < navItems.length; n++) {
    navItems[n].addEventListener('click', function () {
      var target = this.getAttribute('data-page');
      for (var i = 0; i < navItems.length; i++) {
        navItems[i].classList.toggle('active', navItems[i].getAttribute('data-page') === target);
      }
      for (var j = 0; j < pages.length; j++) {
        pages[j].hidden = pages[j].getAttribute('data-page-panel') !== target;
      }
    });
  }

  // General controls
  var genModeSeeBtn = document.getElementById('gen-mode-seethrough');
  var genModeSolidBtn = document.getElementById('gen-mode-solid');
  var genOpacitySlider = document.getElementById('gen-opacity-slider');
  var genOpacityVal = document.getElementById('gen-opacity-val');
  var genTextSlider = document.getElementById('gen-text-slider');
  var genTextVal = document.getElementById('gen-text-val');
  var genTopbarHoverBtn = document.getElementById('gen-topbar-hover');
  var genTopbarAlwaysBtn = document.getElementById('gen-topbar-always');
  var genSidebarHoverBtn = document.getElementById('gen-sidebar-hover');
  var genSidebarAlwaysBtn = document.getElementById('gen-sidebar-always');
  var genSideLeftBtn = document.getElementById('gen-side-left');
  var genSideRightBtn = document.getElementById('gen-side-right');
  var genAiChipsEl = document.getElementById('gen-ai-chips');
  var genPhoneChipsEl = document.getElementById('gen-phone-chips');
  var saveGeneralBtn = document.getElementById('save-general-btn');
  var genSaveStatus = document.getElementById('gen-save-status');
  var genCaptureStatus = document.getElementById('gen-capture-status');
  var genSaveTimer = null;

  var AI_CHIP_DEFS = [
    { id: 'meeting', label: 'Meeting' },
    { id: 'listen', label: 'Listen' },
    { id: 'see', label: 'See' },
    { id: 'seePhone', label: 'See phone' },
    { id: 'retry', label: 'Retry' },
    { id: 'clearHistory', label: 'Clear history' },
    { id: 'newTopic', label: 'New topic' }
  ];
  var PHONE_CHIP_DEFS = [
    { id: 'startStop', label: 'Start / Stop' },
    { id: 'freeze', label: 'Freeze' },
    { id: 'scrollUp', label: 'Scroll up' },
    { id: 'scrollDown', label: 'Scroll down' },
    { id: 'controlPhone', label: 'Control phone' },
    { id: 'fastClear', label: 'Fast / Clear' },
    { id: 'scrollLeft', label: 'Scroll left' },
    { id: 'scrollRight', label: 'Scroll right' },
    { id: 'seePhone', label: 'See phone' }
  ];

  // AI controls
  var groqSlotsEl = document.getElementById('groq-slots');
  var geminiSlotsEl = document.getElementById('gemini-slots');
  var followOffBtn = document.getElementById('followups-off');
  var followOnBtn = document.getElementById('followups-on');
  var webAutoBtn = document.getElementById('web-auto');
  var webAlwaysBtn = document.getElementById('web-always');
  var webNeverBtn = document.getElementById('web-never');
  var profileButtonsEl = document.getElementById('profile-buttons');
  var modelGroqChat = document.getElementById('model-groq-chat');
  var modelGroqWeb = document.getElementById('model-groq-web');
  var modelGroqVision = document.getElementById('model-groq-vision');
  var modelGroqStt = document.getElementById('model-groq-stt');
  var modelGemini = document.getElementById('model-gemini');
  var listenSecSlider = document.getElementById('listen-sec-slider');
  var listenSecVal = document.getElementById('listen-sec-val');
  var saveAiBtn = document.getElementById('save-ai-btn');
  var newTopicBtn = document.getElementById('new-topic-btn');
  var clearHistoryBtn = document.getElementById('clear-history-btn');
  var aiSaveStatus = document.getElementById('ai-save-status');

  // Phone controls
  var phoneQFastBtn = document.getElementById('phone-q-fast');
  var phoneQBalancedBtn = document.getElementById('phone-q-balanced');
  var phoneQClearBtn = document.getElementById('phone-q-clear');
  var phonePicOpSlider = document.getElementById('phone-pic-op-slider');
  var phonePicOpVal = document.getElementById('phone-pic-op-val');
  var phoneInvOnBtn = document.getElementById('phone-inv-on');
  var phoneInvOffBtn = document.getElementById('phone-inv-off');
  var phoneCutoffSlider = document.getElementById('phone-cutoff-slider');
  var phoneCutoffVal = document.getElementById('phone-cutoff-val');
  var phoneBackingSlider = document.getElementById('phone-backing-slider');
  var phoneBackingVal = document.getElementById('phone-backing-val');
  var phoneTrimTop = document.getElementById('phone-trim-top');
  var phoneTrimTopVal = document.getElementById('phone-trim-top-val');
  var phoneTrimBottom = document.getElementById('phone-trim-bottom');
  var phoneTrimBottomVal = document.getElementById('phone-trim-bottom-val');
  var phoneTrimLeft = document.getElementById('phone-trim-left');
  var phoneTrimLeftVal = document.getElementById('phone-trim-left-val');
  var phoneTrimRight = document.getElementById('phone-trim-right');
  var phoneTrimRightVal = document.getElementById('phone-trim-right-val');
  var phoneScrollSpeedSlider = document.getElementById('phone-scroll-speed-slider');
  var phoneScrollSpeedVal = document.getElementById('phone-scroll-speed-val');
  var phoneStepSmallBtn = document.getElementById('phone-step-small');
  var phoneStepMediumBtn = document.getElementById('phone-step-medium');
  var phoneStepHalfBtn = document.getElementById('phone-step-half');
  var phoneRevOffBtn = document.getElementById('phone-rev-off');
  var phoneRevOnBtn = document.getElementById('phone-rev-on');
  var wifiPairAddr = document.getElementById('wifi-pair-addr');
  var wifiPairCode = document.getElementById('wifi-pair-code');
  var wifiPairBtn = document.getElementById('wifi-pair-btn');
  var wifiPairStatus = document.getElementById('wifi-pair-status');
  var wifiConnectAddr = document.getElementById('wifi-connect-addr');
  var wifiConnectBtn = document.getElementById('wifi-connect-btn');
  var wifiConnectStatus = document.getElementById('wifi-connect-status');
  var savePhoneBtn = document.getElementById('save-phone-btn');
  var phoneSaveStatus = document.getElementById('phone-save-status');

  // Draft state
  var draftLookMode = 'seethrough';
  var draftTopBarAutoHide = true;
  var draftSideBarAutoHide = true;
  var draftSideBarSide = 'right';
  var draftAiButtons = ['meeting', 'listen', 'see', 'seePhone', 'retry'];
  var draftPhoneButtons = ['startStop', 'freeze', 'scrollUp', 'scrollDown', 'controlPhone'];
  var draftFollowUps = false;
  var draftWebMode = 'auto';
  var draftActiveProfile = 'Default';
  var loadedProfiles = [];
  var draftPhoneQuality = 'balanced';
  var draftPhoneAutoInvert = true;
  var draftPhonePreferredSerial = null;
  var draftPhoneLastWifiAddr = null;
  var draftScrollStep = 'small';
  var draftScrollReverse = false;
  var keyInputs = [];
  var keySlotsUi = {};

  function setStatus(el, text, kind) {
    el.textContent = text || '';
    el.className = 'slot-status' + (kind ? ' ' + kind : '');
  }

  function renderChipSet(container, defs, selectedList, onToggle) {
    container.innerHTML = '';
    for (var i = 0; i < defs.length; i++) {
      (function (def) {
        var b = document.createElement('button');
        b.type = 'button';
        var on = selectedList.indexOf(def.id) !== -1;
        b.className = on ? 'chip on' : 'chip';
        b.textContent = def.label;
        b.addEventListener('click', function () {
          onToggle(def.id);
        });
        container.appendChild(b);
      })(defs[i]);
    }
  }

  function toggleInList(list, id) {
    var idx = list.indexOf(id);
    if (idx !== -1) {
      if (list.length <= 1) return list; // Always keep at least one button
      return list.filter(function (x) { return x !== id; });
    }
    return list.concat([id]);
  }

  function renderGeneralControls() {
    genModeSeeBtn.classList.toggle('active', draftLookMode === 'seethrough');
    genModeSolidBtn.classList.toggle('active', draftLookMode === 'solid');
    genOpacitySlider.disabled = draftLookMode === 'solid';
    genOpacityVal.textContent = genOpacitySlider.value + '%';
    genTextVal.textContent = genTextSlider.value + '%';
    applySettingsGlass(draftLookMode, Number(genOpacitySlider.value) || 72);
    genTopbarHoverBtn.classList.toggle('active', draftTopBarAutoHide);
    genTopbarAlwaysBtn.classList.toggle('active', !draftTopBarAutoHide);
    genSidebarHoverBtn.classList.toggle('active', draftSideBarAutoHide);
    genSidebarAlwaysBtn.classList.toggle('active', !draftSideBarAutoHide);
    genSideLeftBtn.classList.toggle('active', draftSideBarSide === 'left');
    genSideRightBtn.classList.toggle('active', draftSideBarSide === 'right');

    renderChipSet(genAiChipsEl, AI_CHIP_DEFS, draftAiButtons, function (id) {
      draftAiButtons = toggleInList(draftAiButtons, id);
      renderGeneralControls();
      saveGeneralNow(false);
    });
    renderChipSet(genPhoneChipsEl, PHONE_CHIP_DEFS, draftPhoneButtons, function (id) {
      draftPhoneButtons = toggleInList(draftPhoneButtons, id);
      renderGeneralControls();
      saveGeneralNow(false);
    });
  }

  function updateKeySlotMeta(list) {
    for (var i = 0; i < list.length; i++) {
      var item = list[i];
      var ui = keySlotsUi[item.provider + ':' + item.slot];
      if (!ui) continue;
      ui.tail.textContent = item.hasKey ? item.maskedTail : 'Not set';
      ui.input.placeholder = item.hasKey ? 'Paste new key to replace…' : 'Paste API key…';
      ui.removeBtn.disabled = !item.hasKey;
    }
  }

  function renderKeySlots(statuses) {
    keyInputs = [];
    keySlotsUi = {};
    groqSlotsEl.innerHTML = '';
    geminiSlotsEl.innerHTML = '';
    var map = {};
    for (var i = 0; i < statuses.length; i++) {
      map[statuses[i].provider + ':' + statuses[i].slot] = statuses[i];
    }

    function buildGroup(provider, container) {
      for (var slot = 1; slot <= 3; slot++) {
        (function (s) {
          var meta = map[provider + ':' + s] || { hasKey: false, maskedTail: '' };
          var row = document.createElement('div');
          row.className = 'slot-row';

          var top = document.createElement('div');
          top.className = 'slot-top';

          var lbl = document.createElement('span');
          lbl.className = 'slot-label';
          lbl.textContent = 'Slot ' + s;
          top.appendChild(lbl);

          var tail = document.createElement('span');
          tail.className = 'slot-tail';
          tail.textContent = meta.hasKey ? meta.maskedTail : 'Not set';
          top.appendChild(tail);

          var input = document.createElement('input');
          input.type = 'password';
          input.className = 'slot-input';
          input.autocomplete = 'off';
          input.spellcheck = false;
          input.placeholder = meta.hasKey ? 'Paste new key to replace…' : 'Paste API key…';
          keyInputs.push(input);
          top.appendChild(input);

          var status = document.createElement('div');
          status.className = 'slot-status';

          var saveBtn = document.createElement('button');
          saveBtn.type = 'button';
          saveBtn.className = 'primary-btn';
          saveBtn.textContent = 'Save & Test';
          saveBtn.addEventListener('click', function () {
            var secret = (input.value || '').trim();
            if (!secret) {
              setStatus(status, 'Paste a key first.', 'err');
              return;
            }
            setStatus(status, 'Saving and testing…', '');
            invoke('save_and_test_key_cmd', { provider: provider, slot: s, secret: secret })
              .then(function (msg) {
                input.value = '';
                setStatus(status, msg, 'ok');
                refreshKeys();
              })
              .catch(function (err) {
                input.value = '';
                setStatus(status, String(err || 'Test failed.'), 'err');
                refreshKeys();
              });
          });
          top.appendChild(saveBtn);

          var removeBtn = document.createElement('button');
          removeBtn.type = 'button';
          removeBtn.className = 'danger-btn';
          removeBtn.textContent = 'Remove';
          removeBtn.disabled = !meta.hasKey;
          removeBtn.addEventListener('click', function () {
            input.value = '';
            invoke('remove_key_cmd', { provider: provider, slot: s })
              .then(function () {
                setStatus(status, 'Removed.', '');
                refreshKeys();
              })
              .catch(function (err) {
                setStatus(status, String(err || 'Could not remove.'), 'err');
              });
          });
          top.appendChild(removeBtn);

          keySlotsUi[provider + ':' + s] = { tail: tail, input: input, removeBtn: removeBtn, status: status };
          row.appendChild(top);
          row.appendChild(status);
          container.appendChild(row);
        })(slot);
      }
    }

    buildGroup('groq', groqSlotsEl);
    buildGroup('gemini', geminiSlotsEl);
  }

  function refreshKeys() {
    invoke('get_key_statuses')
      .then(function (list) {
        if (Array.isArray(list)) {
          if (Object.keys(keySlotsUi).length === 6) {
            updateKeySlotMeta(list);
          } else {
            renderKeySlots(list);
          }
        }
      })
      .catch(function () {});
  }

  function renderDraftControls() {
    followOffBtn.classList.toggle('active', !draftFollowUps);
    followOnBtn.classList.toggle('active', draftFollowUps);
    webAutoBtn.classList.toggle('active', draftWebMode === 'auto');
    webAlwaysBtn.classList.toggle('active', draftWebMode === 'always');
    webNeverBtn.classList.toggle('active', draftWebMode === 'never');

    profileButtonsEl.innerHTML = '';
    for (var i = 0; i < loadedProfiles.length; i++) {
      (function (prof) {
        var b = document.createElement('button');
        b.type = 'button';
        b.className =
          'seg-btn' + (prof.name.toLowerCase() === draftActiveProfile.toLowerCase() ? ' active' : '');
        b.textContent = prof.name;
        b.addEventListener('click', function () {
          draftActiveProfile = prof.name;
          if (prof.web && prof.web.mode) {
            draftWebMode = String(prof.web.mode).toLowerCase();
          }
          renderDraftControls();
        });
        profileButtonsEl.appendChild(b);
      })(loadedProfiles[i]);
    }
  }

  function renderPhoneControls() {
    phoneQFastBtn.classList.toggle('active', draftPhoneQuality === 'fast');
    phoneQBalancedBtn.classList.toggle('active', draftPhoneQuality === 'balanced');
    phoneQClearBtn.classList.toggle('active', draftPhoneQuality === 'clear');
    phonePicOpVal.textContent = phonePicOpSlider.value + '%';
    phoneInvOnBtn.classList.toggle('active', draftPhoneAutoInvert);
    phoneInvOffBtn.classList.toggle('active', !draftPhoneAutoInvert);
    phoneCutoffVal.textContent = phoneCutoffSlider.value + '%';
    phoneBackingVal.textContent = phoneBackingSlider.value + '%';
    phoneTrimTopVal.textContent = phoneTrimTop.value + '%';
    phoneTrimBottomVal.textContent = phoneTrimBottom.value + '%';
    phoneTrimLeftVal.textContent = phoneTrimLeft.value + '%';
    phoneTrimRightVal.textContent = phoneTrimRight.value + '%';
    phoneScrollSpeedVal.textContent = phoneScrollSpeedSlider.value + '%';
    phoneStepSmallBtn.classList.toggle('active', draftScrollStep === 'small');
    phoneStepMediumBtn.classList.toggle('active', draftScrollStep === 'medium');
    phoneStepHalfBtn.classList.toggle('active', draftScrollStep === 'half');
    phoneRevOffBtn.classList.toggle('active', !draftScrollReverse);
    phoneRevOnBtn.classList.toggle('active', draftScrollReverse);
  }

  function loadSettings() {
    invoke('get_settings')
      .then(function (s) {
        if (!s) return;
        if (s.look) {
          draftLookMode = s.look.mode === 'solid' ? 'solid' : 'seethrough';
          genOpacitySlider.value = String(s.look.opacityPercent != null ? s.look.opacityPercent : 72);
          genTextSlider.value = String(s.look.textSizePercent != null ? s.look.textSizePercent : 100);
          draftTopBarAutoHide = s.look.topBarAutoHide !== false;
        }
        if (s.sideBar) {
          draftSideBarSide = s.sideBar.side === 'left' ? 'left' : 'right';
          draftSideBarAutoHide = s.sideBar.autoHide !== false;
          if (Array.isArray(s.sideBar.aiButtons)) draftAiButtons = s.sideBar.aiButtons.slice();
          if (Array.isArray(s.sideBar.phoneButtons)) draftPhoneButtons = s.sideBar.phoneButtons.slice();
        }
        if (s.ai) {
          draftFollowUps = !!s.ai.followUps;
          draftActiveProfile = s.ai.activeProfile || 'Default';
          loadedProfiles = Array.isArray(s.ai.profiles) ? s.ai.profiles : [];
          var active = null;
          for (var i = 0; i < loadedProfiles.length; i++) {
            if (loadedProfiles[i].name.toLowerCase() === draftActiveProfile.toLowerCase()) {
              active = loadedProfiles[i];
              break;
            }
          }
          draftWebMode = active && active.web && active.web.mode ? active.web.mode : 'auto';
          var listenSecs = Math.max(15, Math.min(120, s.ai.listenSeconds || 45));
          listenSecSlider.value = String(listenSecs);
          listenSecVal.textContent = listenSecs + 's';
          if (s.ai.models) {
            modelGroqChat.value = s.ai.models.groqChat || '';
            modelGroqWeb.value = s.ai.models.groqWeb || '';
            modelGroqVision.value = s.ai.models.groqVision || '';
            modelGroqStt.value = s.ai.models.groqStt || 'whisper-large-v3-turbo';
            modelGemini.value = s.ai.models.geminiFallback || '';
          }
        }
        if (s.phone) {
          draftPhonePreferredSerial = s.phone.preferredSerial || null;
          draftPhoneLastWifiAddr = s.phone.lastWifiAddr || null;
          draftPhoneQuality = s.phone.qualityMode || 'balanced';
          phonePicOpSlider.value = String(s.phone.pictureOpacity != null ? s.phone.pictureOpacity : 92);
          draftPhoneAutoInvert = s.phone.autoInvert !== false;
          phoneCutoffSlider.value = String(s.phone.darkCutoff != null ? s.phone.darkCutoff : 18);
          phoneBackingSlider.value = String(s.phone.backingPercent != null ? s.phone.backingPercent : 35);
          phoneTrimTop.value = String(s.phone.trimTop || 0);
          phoneTrimBottom.value = String(s.phone.trimBottom || 0);
          phoneTrimLeft.value = String(s.phone.trimLeft || 0);
          phoneTrimRight.value = String(s.phone.trimRight || 0);
          phoneScrollSpeedSlider.value = String(s.phone.scrollSpeedPercent || 40);
          draftScrollStep = s.phone.scrollStep || 'small';
          draftScrollReverse = !!s.phone.scrollReverse;
          if (draftPhoneLastWifiAddr && !wifiConnectAddr.value) {
            wifiConnectAddr.value = draftPhoneLastWifiAddr;
          }
        }
        genSaveStatus.textContent = '';
        aiSaveStatus.textContent = '';
        phoneSaveStatus.textContent = '';
        renderGeneralControls();
        renderDraftControls();
        renderPhoneControls();
      })
      .catch(function () {});
  }

  function refreshCaptureStatus() {
    invoke('get_diag')
      .then(function (d) {
        if (!d) return;
        genCaptureStatus.textContent =
          (d.protected && d.affinity === 17 ? 'Capture protection: hidden (affinity 17)' : 'Capture protection warning: affinity ' + d.affinity) +
          ' · ' +
          Math.round((d.scaleFactor || 1) * 100) +
          '% scaling';
      })
      .catch(function () {});
  }

  function discardUnsaved() {
    for (var i = 0; i < keyInputs.length; i++) {
      keyInputs[i].value = '';
    }
    var keys = Object.keys(keySlotsUi);
    for (var j = 0; j < keys.length; j++) {
      setStatus(keySlotsUi[keys[j]].status, '', '');
    }
    genSaveStatus.textContent = '';
    aiSaveStatus.textContent = '';
    phoneSaveStatus.textContent = '';
    wifiPairCode.value = '';
    wifiPairAddr.value = '';
    setStatus(wifiPairStatus, '', '');
    setStatus(wifiConnectStatus, '', '');
    loadSettings();
    refreshKeys();
  }

  // Save General settings immediately on every click or slider move
  function commitGeneralSave() {
    genSaveStatus.className = 'status-text';
    genSaveStatus.textContent = 'Saving…';
    Promise.all([
      invoke('update_look_cmd', {
        look: {
          mode: draftLookMode,
          opacityPercent: Number(genOpacitySlider.value) || 72,
          textSizePercent: Number(genTextSlider.value) || 100,
          topBarAutoHide: draftTopBarAutoHide
        }
      }),
      invoke('update_sidebar_settings_cmd', {
        sideBar: {
          side: draftSideBarSide,
          autoHide: draftSideBarAutoHide,
          aiButtons: draftAiButtons,
          phoneButtons: draftPhoneButtons
        }
      })
    ])
      .then(function () {
        genSaveStatus.textContent = 'Applied & saved.';
      })
      .catch(function (err) {
        genSaveStatus.className = 'status-text err';
        genSaveStatus.textContent = String(err || 'Could not save.');
      });
  }

  function saveGeneralNow(debounce) {
    if (genSaveTimer) {
      clearTimeout(genSaveTimer);
      genSaveTimer = null;
    }
    if (debounce) {
      genSaveTimer = setTimeout(commitGeneralSave, 120);
    } else {
      commitGeneralSave();
    }
  }

  // General event listeners (all apply immediately)
  genModeSeeBtn.addEventListener('click', function () { draftLookMode = 'seethrough'; renderGeneralControls(); saveGeneralNow(false); });
  genModeSolidBtn.addEventListener('click', function () { draftLookMode = 'solid'; renderGeneralControls(); saveGeneralNow(false); });
  genOpacitySlider.addEventListener('input', function () { renderGeneralControls(); saveGeneralNow(true); });
  genTextSlider.addEventListener('input', function () { renderGeneralControls(); saveGeneralNow(true); });
  genTopbarHoverBtn.addEventListener('click', function () { draftTopBarAutoHide = true; renderGeneralControls(); saveGeneralNow(false); });
  genTopbarAlwaysBtn.addEventListener('click', function () { draftTopBarAutoHide = false; renderGeneralControls(); saveGeneralNow(false); });
  genSidebarHoverBtn.addEventListener('click', function () { draftSideBarAutoHide = true; renderGeneralControls(); saveGeneralNow(false); });
  genSidebarAlwaysBtn.addEventListener('click', function () { draftSideBarAutoHide = false; renderGeneralControls(); saveGeneralNow(false); });
  genSideLeftBtn.addEventListener('click', function () { draftSideBarSide = 'left'; renderGeneralControls(); saveGeneralNow(false); });
  genSideRightBtn.addEventListener('click', function () { draftSideBarSide = 'right'; renderGeneralControls(); saveGeneralNow(false); });

  if (saveGeneralBtn) {
    saveGeneralBtn.addEventListener('click', function () { saveGeneralNow(false); });
  }

  // AI event listeners
  followOffBtn.addEventListener('click', function () { draftFollowUps = false; renderDraftControls(); });
  followOnBtn.addEventListener('click', function () { draftFollowUps = true; renderDraftControls(); });
  webAutoBtn.addEventListener('click', function () { draftWebMode = 'auto'; renderDraftControls(); });
  webAlwaysBtn.addEventListener('click', function () { draftWebMode = 'always'; renderDraftControls(); });
  webNeverBtn.addEventListener('click', function () { draftWebMode = 'never'; renderDraftControls(); });
  listenSecSlider.addEventListener('input', function () { listenSecVal.textContent = listenSecSlider.value + 's'; });

  saveAiBtn.addEventListener('click', function () {
    aiSaveStatus.className = 'status-text';
    aiSaveStatus.textContent = 'Saving…';
    invoke('update_ai_settings_cmd', {
      payload: {
        followUps: draftFollowUps,
        listenSeconds: Number(listenSecSlider.value) || 45,
        webMode: draftWebMode,
        activeProfile: draftActiveProfile,
        models: {
          groqChat: modelGroqChat.value.trim(),
          groqWeb: modelGroqWeb.value.trim(),
          groqVision: modelGroqVision.value.trim(),
          groqStt: modelGroqStt.value.trim(),
          geminiFallback: modelGemini.value.trim()
        }
      }
    })
      .then(function () {
        aiSaveStatus.textContent = 'Saved.';
        loadSettings();
      })
      .catch(function (err) {
        aiSaveStatus.className = 'status-text err';
        aiSaveStatus.textContent = String(err || 'Could not save.');
      });
  });

  newTopicBtn.addEventListener('click', function () {
    invoke('new_topic_cmd').catch(function () {});
    aiSaveStatus.className = 'status-text';
    aiSaveStatus.textContent = 'New topic started.';
  });

  clearHistoryBtn.addEventListener('click', function () {
    invoke('clear_history_cmd').catch(function () {});
    aiSaveStatus.className = 'status-text';
    aiSaveStatus.textContent = 'History cleared.';
  });

  // Phone event listeners
  phoneQFastBtn.addEventListener('click', function () { draftPhoneQuality = 'fast'; renderPhoneControls(); });
  phoneQBalancedBtn.addEventListener('click', function () { draftPhoneQuality = 'balanced'; renderPhoneControls(); });
  phoneQClearBtn.addEventListener('click', function () { draftPhoneQuality = 'clear'; renderPhoneControls(); });
  phoneInvOnBtn.addEventListener('click', function () { draftPhoneAutoInvert = true; renderPhoneControls(); });
  phoneInvOffBtn.addEventListener('click', function () { draftPhoneAutoInvert = false; renderPhoneControls(); });

  [
    phonePicOpSlider,
    phoneCutoffSlider,
    phoneBackingSlider,
    phoneTrimTop,
    phoneTrimBottom,
    phoneTrimLeft,
    phoneTrimRight,
    phoneScrollSpeedSlider
  ].forEach(function (el) {
    el.addEventListener('input', renderPhoneControls);
  });

  phoneStepSmallBtn.addEventListener('click', function () { draftScrollStep = 'small'; renderPhoneControls(); });
  phoneStepMediumBtn.addEventListener('click', function () { draftScrollStep = 'medium'; renderPhoneControls(); });
  phoneStepHalfBtn.addEventListener('click', function () { draftScrollStep = 'half'; renderPhoneControls(); });
  phoneRevOffBtn.addEventListener('click', function () { draftScrollReverse = false; renderPhoneControls(); });
  phoneRevOnBtn.addEventListener('click', function () { draftScrollReverse = true; renderPhoneControls(); });

  wifiPairBtn.addEventListener('click', function () {
    var addr = (wifiPairAddr.value || '').trim();
    var code = (wifiPairCode.value || '').trim();
    wifiPairCode.value = '';
    if (!addr || !code) {
      setStatus(wifiPairStatus, 'Enter both pairing IP:port and 6-digit code.', 'err');
      return;
    }
    setStatus(wifiPairStatus, 'Pairing…', '');
    invoke('phone_wifi_pair_cmd', { addr: addr, code: code })
      .then(function (msg) {
        setStatus(wifiPairStatus, msg, 'ok');
      })
      .catch(function (err) {
        setStatus(wifiPairStatus, String(err || 'Pairing failed.'), 'err');
      });
  });

  wifiConnectBtn.addEventListener('click', function () {
    var addr = (wifiConnectAddr.value || '').trim();
    if (!addr) {
      setStatus(wifiConnectStatus, 'Enter the Wi-Fi connect IP:port.', 'err');
      return;
    }
    setStatus(wifiConnectStatus, 'Connecting…', '');
    invoke('phone_wifi_connect_cmd', { addr: addr })
      .then(function (msg) {
        setStatus(wifiConnectStatus, msg || 'Connected.', 'ok');
      })
      .catch(function (err) {
        setStatus(wifiConnectStatus, String(err || 'Could not connect.'), 'err');
      });
  });

  savePhoneBtn.addEventListener('click', function () {
    phoneSaveStatus.className = 'status-text';
    phoneSaveStatus.textContent = 'Saving…';
    invoke('update_phone_settings_cmd', {
      payload: {
        preferredSerial: draftPhonePreferredSerial,
        lastWifiAddr: draftPhoneLastWifiAddr,
        qualityMode: draftPhoneQuality,
        pictureOpacity: Number(phonePicOpSlider.value) || 92,
        autoInvert: draftPhoneAutoInvert,
        darkCutoff: Number(phoneCutoffSlider.value) || 0,
        backingPercent: Number(phoneBackingSlider.value) || 0,
        trimTop: Number(phoneTrimTop.value) || 0,
        trimBottom: Number(phoneTrimBottom.value) || 0,
        trimLeft: Number(phoneTrimLeft.value) || 0,
        trimRight: Number(phoneTrimRight.value) || 0,
        scrollSpeedPercent: Number(phoneScrollSpeedSlider.value) || 40,
        scrollStep: draftScrollStep,
        scrollReverse: draftScrollReverse
      }
    })
      .then(function () {
        phoneSaveStatus.textContent = 'Saved. Quality changes apply right away (Control turns Off).';
        loadSettings();
      })
      .catch(function (err) {
        phoneSaveStatus.className = 'status-text err';
        phoneSaveStatus.textContent = String(err || 'Could not save.');
      });
  });

  listen('panic', discardUnsaved).catch(function () {});
  listen('settings_changed', function (ev) {
    if (ev.payload && ev.payload.look) {
      applySettingsGlass(ev.payload.look.mode, ev.payload.look.opacityPercent);
    }
  }).catch(function () {});
  listen('settings_opened', function () {
    loadSettings();
    refreshKeys();
    refreshCaptureStatus();
  }).catch(function () {});

  window.addEventListener('load', function () {
    loadSettings();
    refreshKeys();
    refreshCaptureStatus();
  });
})();

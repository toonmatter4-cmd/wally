(function () {
  'use strict';

  var tauri = window.__TAURI__;
  var invoke = tauri.core.invoke;
  var listen = tauri.event.listen;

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

  var draftFollowUps = false;
  var draftWebMode = 'auto';
  var draftActiveProfile = 'Default';
  var loadedProfiles = [];
  var keyInputs = [];
  var keyStatuses = {};

  function setStatus(el, text, kind) {
    el.textContent = text || '';
    el.className = 'slot-status' + (kind ? ' ' + kind : '');
  }

  var keySlotsUi = {};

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
    keyStatuses = map;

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
            invoke('save_and_test_key_cmd', {
              provider: provider,
              slot: s,
              secret: secret
            })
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

  function loadSettings() {
    invoke('get_settings')
      .then(function (s) {
        if (!s || !s.ai) return;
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
        aiSaveStatus.textContent = '';
        renderDraftControls();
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
    aiSaveStatus.textContent = '';
    loadSettings();
    refreshKeys();
  }

  followOffBtn.addEventListener('click', function () {
    draftFollowUps = false;
    renderDraftControls();
  });
  followOnBtn.addEventListener('click', function () {
    draftFollowUps = true;
    renderDraftControls();
  });

  webAutoBtn.addEventListener('click', function () {
    draftWebMode = 'auto';
    renderDraftControls();
  });
  webAlwaysBtn.addEventListener('click', function () {
    draftWebMode = 'always';
    renderDraftControls();
  });
  webNeverBtn.addEventListener('click', function () {
    draftWebMode = 'never';
    renderDraftControls();
  });

  listenSecSlider.addEventListener('input', function () {
    listenSecVal.textContent = listenSecSlider.value + 's';
  });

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

  listen('panic', discardUnsaved).catch(function () {});
  listen('settings_opened', function () {
    loadSettings();
    refreshKeys();
  }).catch(function () {});

  window.addEventListener('load', function () {
    loadSettings();
    refreshKeys();
  });

  // Unused map kept updated for future slots
  void keyStatuses;
})();

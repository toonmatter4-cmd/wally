// Pure side-bar button catalog and layout-fit math for Step 1.
// Kept free of DOM and Tauri calls so it can be tested with `node --test`.
(function (root) {
  'use strict';

  var MIN_WINDOW_W = 370;
  var MIN_WINDOW_H = 340;
  var FRAME_PAD = 6;
  var TOP_BAR_SLOT_H = 88;
  var BODY_GAP = 6;
  var SIDEBAR_PAD = 6;
  var SIDEBAR_GAP = 4;
  var SIDEBAR_BTN_W = 120;
  var SIDEBAR_BTN_H = 36;
  var SIDEBAR_MAX_ROWS = 5;

  var AI_BUTTONS = {
    meeting: { id: 'meeting', label: 'Meeting: Off', note: 'Meeting audio arrives in Step 2.' },
    listen: { id: 'listen', label: 'Listen', note: 'Listen arrives in Step 2.' },
    see: { id: 'see', label: 'See', note: 'See arrives in Step 2.' },
    seePhone: { id: 'seePhone', label: 'See phone', note: 'See phone arrives in Step 4.' },
    retry: { id: 'retry', label: 'Retry', note: 'Retry arrives in Step 2.' },
    clearHistory: { id: 'clearHistory', label: 'Clear history', note: 'Clear history arrives in Step 2.' },
    newTopic: { id: 'newTopic', label: 'New topic', note: 'New topic arrives in Step 2.' },
    cancel: { id: 'cancel', label: 'Cancel', note: 'Cancel arrives in Step 2.' }
  };

  var PHONE_BUTTONS = {
    startStop: { id: 'startStop', label: 'Start / Stop', note: 'Phone mirroring arrives in Step 3.' },
    freeze: { id: 'freeze', label: 'Freeze', note: 'Freeze arrives in Step 3.' },
    scrollUp: { id: 'scrollUp', label: 'Scroll up', note: 'Scroll up arrives in Step 3.' },
    scrollDown: { id: 'scrollDown', label: 'Scroll down', note: 'Scroll down arrives in Step 3.' },
    controlPhone: { id: 'controlPhone', label: 'Control phone', note: 'Control phone arrives in Step 3.' },
    fastClear: { id: 'fastClear', label: 'Fast / Clear', note: 'Fast / Clear arrives in Step 3.' },
    scrollLeft: { id: 'scrollLeft', label: 'Scroll left', note: 'Scroll left arrives in Step 3.' },
    scrollRight: { id: 'scrollRight', label: 'Scroll right', note: 'Scroll right arrives in Step 3.' },
    seePhone: { id: 'seePhone', label: 'See phone', note: 'See phone arrives in Step 4.' }
  };

  var AI_DEFAULT_IDS = ['meeting', 'listen', 'see', 'seePhone', 'retry'];
  var PHONE_DEFAULT_IDS = ['startStop', 'freeze', 'scrollUp', 'scrollDown', 'controlPhone'];

  function resolveButtons(tab, configuredIds, includeCancel) {
    var catalog = tab === 'phone' ? PHONE_BUTTONS : AI_BUTTONS;
    var defaults = tab === 'phone' ? PHONE_DEFAULT_IDS : AI_DEFAULT_IDS;
    var source = Array.isArray(configuredIds) && configuredIds.length > 0 ? configuredIds : defaults;
    var out = [];
    var seen = {};
    for (var i = 0; i < source.length; i++) {
      var id = source[i];
      if (catalog[id] && !seen[id] && id !== 'cancel') {
        seen[id] = true;
        out.push(catalog[id]);
      }
    }
    if (out.length === 0) {
      for (var j = 0; j < defaults.length; j++) {
        out.push(catalog[defaults[j]]);
      }
    }
    if (tab !== 'phone' && includeCancel) {
      out.push(AI_BUTTONS.cancel);
    }
    return out;
  }

  function sidebarDimensions(buttonCount) {
    var count = Math.max(1, buttonCount);
    var rows = Math.min(SIDEBAR_MAX_ROWS, count);
    var cols = Math.ceil(count / SIDEBAR_MAX_ROWS);
    var width = cols * SIDEBAR_BTN_W + (cols - 1) * SIDEBAR_GAP + SIDEBAR_PAD * 2;
    var height = rows * SIDEBAR_BTN_H + (rows - 1) * SIDEBAR_GAP + SIDEBAR_PAD * 2;
    return { rows: rows, cols: cols, width: width, height: height };
  }

  function fitsInMinimumWindow(buttonCount) {
    var dim = sidebarDimensions(buttonCount);
    var usableW = MIN_WINDOW_W - FRAME_PAD * 2;
    var usableH = MIN_WINDOW_H - FRAME_PAD * 2 - TOP_BAR_SLOT_H - BODY_GAP;
    return dim.width <= usableW && dim.height <= usableH;
  }

  var api = {
    MIN_WINDOW_W: MIN_WINDOW_W,
    MIN_WINDOW_H: MIN_WINDOW_H,
    TOP_BAR_SLOT_H: TOP_BAR_SLOT_H,
    SIDEBAR_BTN_W: SIDEBAR_BTN_W,
    SIDEBAR_BTN_H: SIDEBAR_BTN_H,
    SIDEBAR_MAX_ROWS: SIDEBAR_MAX_ROWS,
    AI_BUTTONS: AI_BUTTONS,
    PHONE_BUTTONS: PHONE_BUTTONS,
    AI_DEFAULT_IDS: AI_DEFAULT_IDS,
    PHONE_DEFAULT_IDS: PHONE_DEFAULT_IDS,
    resolveButtons: resolveButtons,
    sidebarDimensions: sidebarDimensions,
    fitsInMinimumWindow: fitsInMinimumWindow
  };

  if (typeof module !== 'undefined' && module.exports) {
    module.exports = api;
  } else {
    root.WallyLayout = api;
  }
})(typeof window !== 'undefined' ? window : globalThis);

// Pure binary envelope parser and frame guard helpers (DOM-free for `node --test`).
// Ported from `reference/sally/frontend/shared/protocol.js`, extended with `streamGen`
// so late video frames after Stop or Panic are always dropped.
(function (root) {
  'use strict';

  function parseEnvelope(buf) {
    if (!buf || buf.byteLength < 1) return null;
    var view = new DataView(buf);
    var type = view.getUint8(0);
    if (type === 1 && view.byteLength >= 13) {
      return {
        type: 'session',
        streamGen: view.getUint32(1, true),
        width: view.getUint32(5, true),
        height: view.getUint32(9, true)
      };
    }
    if (type === 2 && view.byteLength >= 22) {
      var flags = view.getUint8(1);
      var streamGen = view.getUint32(2, true);
      var ptsLo = view.getUint32(6, true);
      var ptsHi = view.getUint32(10, true);
      return {
        type: 'frame',
        streamGen: streamGen,
        isConfig: (flags & 1) !== 0,
        isKey: (flags & 2) !== 0,
        ptsUs: ptsHi * 4294967296 + ptsLo,
        rustRecvMs: view.getFloat64(14, true),
        payload: new Uint8Array(buf, 22)
      };
    }
    return null;
  }

  function shouldAcceptPacket(msg, activeGen, running) {
    if (!running || !msg || activeGen <= 0) return false;
    return msg.streamGen === activeGen;
  }

  function concatBytes(a, b) {
    var out = new Uint8Array(a.length + b.length);
    out.set(a, 0);
    out.set(b, a.length);
    return out;
  }

  function dotClassForState(state) {
    if (state === 'live') return 'green';
    if (state === 'connecting' || state === 'reconnecting') return 'amber';
    return 'red';
  }

  function clampTrimPercent(val) {
    var n = Number(val);
    if (!isFinite(n) || n < 0) return 0;
    if (n > 45) return 45;
    return n;
  }

  // Returns integer source crop rectangle on the raw decoded VideoFrame matching the WebGL2 trim
  // percentages, always leaving at least 10% width and height (and at least 1px).
  function cropRectForTrim(width, height, trim) {
    var w = Math.max(1, Math.round(Number(width) || 0));
    var h = Math.max(1, Math.round(Number(height) || 0));
    var cfg = trim || {};
    var cropL = clampTrimPercent(cfg.trimLeft) / 100;
    var cropR = clampTrimPercent(cfg.trimRight) / 100;
    var cropT = clampTrimPercent(cfg.trimTop) / 100;
    var cropB = clampTrimPercent(cfg.trimBottom) / 100;

    var sx = Math.max(0, Math.min(w - 1, Math.round(w * cropL)));
    var sy = Math.max(0, Math.min(h - 1, Math.round(h * cropT)));
    var maxSw = w - sx;
    var maxSh = h - sy;
    var fracW = Math.max(0.1, 1 - cropL - cropR);
    var fracH = Math.max(0.1, 1 - cropT - cropB);
    var sw = Math.max(1, Math.min(maxSw, Math.round(w * fracW)));
    var sh = Math.max(1, Math.min(maxSh, Math.round(h * fracH)));
    return { sx: sx, sy: sy, sw: sw, sh: sh };
  }

  // Holds the single latest raw phone VideoFrame (or frozen frame) across both tabs.
  // When the Phone tab is hidden (e.g. user is on the AI tab), incoming live frames still replace
  // the held frame immediately so `See phone` never sends a stale picture.
  function createLatestFrameHolder() {
    var state = { frame: null, gen: -1, hasFrame: false };

    function safeClose(f, onClose) {
      if (!f) return;
      if (typeof onClose === 'function') {
        onClose(f);
      } else if (typeof f.close === 'function') {
        try {
          f.close();
        } catch (e) {}
      }
    }

    return {
      acceptFrame: function (frame, msgGen, activeGen, running, isFrozen, isVisible, onClose) {
        if (!frame) return { accepted: false, shouldDraw: false, frame: null };
        if (!running || activeGen <= 0 || msgGen !== activeGen) {
          safeClose(frame, onClose);
          return { accepted: false, shouldDraw: false, frame: null };
        }
        if (isFrozen && state.frame) {
          safeClose(frame, onClose);
          return { accepted: false, shouldDraw: false, frame: state.frame };
        }
        if (state.frame && state.frame !== frame) {
          safeClose(state.frame, onClose);
        }
        state.frame = frame;
        state.gen = msgGen;
        state.hasFrame = true;
        return { accepted: true, shouldDraw: !!isVisible, frame: frame };
      },
      clear: function (onClose) {
        if (state.frame) {
          safeClose(state.frame, onClose);
        }
        state.frame = null;
        state.gen = -1;
        state.hasFrame = false;
      },
      get: function () {
        return { frame: state.frame, gen: state.gen, hasFrame: state.hasFrame };
      }
    };
  }

  var api = {
    parseEnvelope: parseEnvelope,
    shouldAcceptPacket: shouldAcceptPacket,
    concatBytes: concatBytes,
    dotClassForState: dotClassForState,
    cropRectForTrim: cropRectForTrim,
    createLatestFrameHolder: createLatestFrameHolder
  };

  if (typeof module !== 'undefined' && module.exports) {
    module.exports = api;
  } else {
    root.WallyProtocol = api;
  }
})(typeof window !== 'undefined' ? window : globalThis);

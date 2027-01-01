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

  var api = {
    parseEnvelope: parseEnvelope,
    shouldAcceptPacket: shouldAcceptPacket,
    concatBytes: concatBytes,
    dotClassForState: dotClassForState
  };

  if (typeof module !== 'undefined' && module.exports) {
    module.exports = api;
  } else {
    root.WallyProtocol = api;
  }
})(typeof window !== 'undefined' ? window : globalThis);

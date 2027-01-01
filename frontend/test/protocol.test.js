'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {
  parseEnvelope,
  shouldAcceptPacket,
  concatBytes,
  dotClassForState,
  cropRectForTrim,
  createLatestFrameHolder
} = require('../shared/protocol.js');

test('parses session envelope with streamGen', () => {
  const buf = new ArrayBuffer(13);
  const v = new DataView(buf);
  v.setUint8(0, 1);
  v.setUint32(1, 4, true);
  v.setUint32(5, 720, true);
  v.setUint32(9, 1600, true);
  const msg = parseEnvelope(buf);
  assert.deepEqual(msg, { type: 'session', streamGen: 4, width: 720, height: 1600 });
});

test('parses frame envelope with streamGen, config, and keyframe flags', () => {
  const payload = new Uint8Array([0, 0, 0, 1, 0x65]);
  const buf = new ArrayBuffer(22 + payload.length);
  const v = new DataView(buf);
  v.setUint8(0, 2);
  v.setUint8(1, 2); // keyframe
  v.setUint32(2, 7, true);
  v.setUint32(6, 5000, true);
  v.setUint32(10, 0, true);
  v.setFloat64(14, 1234.5, true);
  new Uint8Array(buf, 22).set(payload);

  const msg = parseEnvelope(buf);
  assert.equal(msg.type, 'frame');
  assert.equal(msg.streamGen, 7);
  assert.equal(msg.isConfig, false);
  assert.equal(msg.isKey, true);
  assert.equal(msg.ptsUs, 5000);
  assert.equal(msg.rustRecvMs, 1234.5);
  assert.deepEqual(Array.from(msg.payload), Array.from(payload));
});

test('returns null for truncated envelope', () => {
  assert.equal(parseEnvelope(new ArrayBuffer(3)), null);
  assert.equal(parseEnvelope(new ArrayBuffer(10)), null);
});

test('concatBytes joins SPS/PPS and keyframe', () => {
  const merged = concatBytes(new Uint8Array([1, 2]), new Uint8Array([3, 4, 5]));
  assert.deepEqual(Array.from(merged), [1, 2, 3, 4, 5]);
});

test('dotClassForState maps spec colors', () => {
  assert.equal(dotClassForState('live'), 'green');
  assert.equal(dotClassForState('connecting'), 'amber');
  assert.equal(dotClassForState('reconnecting'), 'amber');
  assert.equal(dotClassForState('disconnected'), 'red');
  assert.equal(dotClassForState('idle'), 'red');
});

test('shouldAcceptPacket drops late frames after Panic or Stop and accepts new Start', () => {
  const oldMsg = { type: 'frame', streamGen: 1 };
  const newMsg = { type: 'frame', streamGen: 2 };
  assert.equal(shouldAcceptPacket(oldMsg, 1, true), true);
  // After Panic/Stop:
  assert.equal(shouldAcceptPacket(oldMsg, -1, false), false);
  assert.equal(shouldAcceptPacket(oldMsg, 1, false), false);
  // After Start again with a new generation:
  assert.equal(shouldAcceptPacket(oldMsg, 2, true), false);
  assert.equal(shouldAcceptPacket(newMsg, 2, true), true);
});

test('cropRectForTrim applies edge trim percentages cleanly and never goes out of bounds', () => {
  assert.deepEqual(
    cropRectForTrim(1080, 2392, { trimLeft: 0, trimRight: 0, trimTop: 0, trimBottom: 0 }),
    { sx: 0, sy: 0, sw: 1080, sh: 2392 }
  );
  assert.deepEqual(
    cropRectForTrim(1000, 2000, { trimLeft: 5, trimRight: 10, trimTop: 4, trimBottom: 6 }),
    { sx: 50, sy: 80, sw: 850, sh: 1800 }
  );
  // Extreme trim is clamped safely and keeps at least 10% inside bounds.
  const extreme = cropRectForTrim(100, 200, {
    trimLeft: 90,
    trimRight: 90,
    trimTop: 90,
    trimBottom: 90
  });
  assert.ok(extreme.sx >= 0 && extreme.sx + extreme.sw <= 100);
  assert.ok(extreme.sy >= 0 && extreme.sy + extreme.sh <= 200);
  assert.equal(extreme.sw, 10);
  assert.equal(extreme.sh, 20);
});

test('createLatestFrameHolder stays fresh while on AI tab, keeps frozen frame, drops stale gen, and clears', () => {
  const closed = [];
  const makeFrame = (id) => ({
    id,
    close() {
      closed.push(id);
    }
  });
  const holder = createLatestFrameHolder();

  // While on AI tab (isVisible = false), live frames still replace the old frame immediately.
  const f1 = makeFrame('f1');
  const f2 = makeFrame('f2');
  const r1 = holder.acceptFrame(f1, 1, 1, true, false, false);
  assert.equal(r1.accepted, true);
  assert.equal(r1.shouldDraw, false);
  const r2 = holder.acceptFrame(f2, 1, 1, true, false, false);
  assert.equal(r2.accepted, true);
  assert.equal(r2.shouldDraw, false);
  assert.equal(holder.get().frame.id, 'f2');
  assert.deepEqual(closed, ['f1']);

  // While frozen, incoming frames are rejected and the frozen frame stays untouched.
  const f3 = makeFrame('f3');
  const r3 = holder.acceptFrame(f3, 1, 1, true, true, true);
  assert.equal(r3.accepted, false);
  assert.equal(holder.get().frame.id, 'f2');
  assert.deepEqual(closed, ['f1', 'f3']);

  // Stale generation is always rejected and closed.
  const fOld = makeFrame('fOld');
  const rOld = holder.acceptFrame(fOld, 1, 2, true, false, true);
  assert.equal(rOld.accepted, false);
  assert.deepEqual(closed, ['f1', 'f3', 'fOld']);

  // Clear (on Stop, disconnect, reconnecting, or Panic) closes held frame and resets state.
  holder.clear();
  assert.equal(holder.get().hasFrame, false);
  assert.equal(holder.get().frame, null);
  assert.equal(holder.get().gen, -1);
  assert.deepEqual(closed, ['f1', 'f3', 'fOld', 'f2']);
});

'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {
  parseEnvelope,
  shouldAcceptPacket,
  concatBytes,
  dotClassForState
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

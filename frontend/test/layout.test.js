'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {
  AI_BUTTONS,
  PHONE_BUTTONS,
  AI_DEFAULT_IDS,
  PHONE_DEFAULT_IDS,
  resolveButtons,
  sidebarDimensions,
  fitsInMinimumWindow
} = require('../shared/layout.js');

test('all 9 Phone buttons fit in minimum window using 2 columns without shrinking', () => {
  const allPhone = Object.keys(PHONE_BUTTONS);
  assert.equal(allPhone.length, 9);
  const dim = sidebarDimensions(allPhone.length);
  assert.equal(dim.cols, 2);
  assert.equal(dim.rows, 5);
  assert.equal(fitsInMinimumWindow(allPhone.length), true);
});

test('all 8 AI buttons including Cancel fit in minimum window using 2 columns', () => {
  const aiWithoutCancel = Object.keys(AI_BUTTONS).filter((id) => id !== 'cancel');
  const resolved = resolveButtons('ai', aiWithoutCancel, true);
  assert.equal(resolved.length, 8);
  assert.equal(resolved[resolved.length - 1].id, 'cancel');
  const dim = sidebarDimensions(resolved.length);
  assert.equal(dim.cols, 2);
  assert.equal(dim.rows, 5);
  assert.equal(fitsInMinimumWindow(resolved.length), true);
});

test('defaults match SPEC.md: 5 AI buttons and 5 Phone buttons', () => {
  assert.deepEqual(
    resolveButtons('ai', [], false).map((b) => b.id),
    AI_DEFAULT_IDS
  );
  assert.deepEqual(
    resolveButtons('phone', [], false).map((b) => b.id),
    PHONE_DEFAULT_IDS
  );
  assert.equal(AI_DEFAULT_IDS.length, 5);
  assert.equal(PHONE_DEFAULT_IDS.length, 5);
});

test('every unbuilt button gives an arrives in Step N note and Meeting starts Off', () => {
  for (const btn of Object.values(AI_BUTTONS)) {
    assert.match(btn.note, /arrives in Step \d\./);
  }
  for (const btn of Object.values(PHONE_BUTTONS)) {
    assert.match(btn.note, /arrives in Step \d\./);
  }
  assert.match(AI_BUTTONS.meeting.label, /Off/);
});

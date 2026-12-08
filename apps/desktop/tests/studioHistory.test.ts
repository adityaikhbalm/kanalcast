import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  createStudioHistory,
  pushStudioHistory,
  redoStudioHistory,
  undoStudioHistory,
  type StudioEditSnapshot,
} from '../src/lib/studioHistory.ts';

function makeSnap(start: number, end: number, pan = 0): StudioEditSnapshot {
  return {
    clipStart: start,
    clipEnd: end,
    clipPanX: pan,
    clipCropMode: 'crop',
    montageSegments: [],
    recommendedClips: [],
  };
}

describe('studioHistory', () => {
  it('supports undo and redo with deep-cloned snapshots', () => {
    let stack = createStudioHistory(10);
    const s0 = makeSnap(0, 30, 0);
    const s1 = makeSnap(5, 35, 0.2);
    const s2 = makeSnap(10, 45, -0.3);

    stack = pushStudioHistory(stack, s0);
    stack = pushStudioHistory(stack, s1);
    assert.equal(stack.past.length, 2);

    const u1 = undoStudioHistory(stack, s2);
    assert.equal(u1.restored?.clipStart, 5);
    assert.equal(u1.restored?.clipPanX, 0.2);
    assert.equal(u1.stack.future.length, 1);

    const u2 = undoStudioHistory(u1.stack, u1.restored!);
    assert.equal(u2.restored?.clipStart, 0);
    assert.equal(u2.stack.past.length, 0);
    assert.equal(u2.stack.future.length, 2);

    const r1 = redoStudioHistory(u2.stack, u2.restored!);
    assert.equal(r1.restored?.clipStart, 5);
    const r2 = redoStudioHistory(r1.stack, r1.restored!);
    assert.equal(r2.restored?.clipStart, 10);
    assert.equal(r2.stack.future.length, 0);
  });

  it('caps history length and deduplicates consecutive identical states', () => {
    let stack = createStudioHistory(3);
    stack = pushStudioHistory(stack, makeSnap(0, 10));
    stack = pushStudioHistory(stack, makeSnap(0, 10));
    assert.equal(stack.past.length, 1);

    stack = pushStudioHistory(stack, makeSnap(1, 11));
    stack = pushStudioHistory(stack, makeSnap(2, 12));
    stack = pushStudioHistory(stack, makeSnap(3, 13));
    assert.equal(stack.past.length, 3);
    assert.equal(stack.past[0].clipStart, 1);
    assert.equal(stack.past[2].clipStart, 3);
  });
});

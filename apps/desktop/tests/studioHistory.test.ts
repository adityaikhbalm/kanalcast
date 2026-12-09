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

  it('deep-clones and restores montagePlans, selection IDs, and transition', () => {
    let stack = createStudioHistory(10);
    const before: StudioEditSnapshot = {
      ...makeSnap(0, 20),
      montagePlans: [
        {
          id: 'plan-1',
          label: 'Plan A',
          reason: 'Hook',
          transition: 'cut',
          segments: [{ start_sec: 1, end_sec: 8, role: 'Hook', note: 'A' }],
        },
      ],
      selectedMontageId: 'plan-1',
      selectedPresetId: 'clip-1',
      montageTransition: 'cut',
    };
    const after: StudioEditSnapshot = {
      ...makeSnap(0, 20),
      montagePlans: [
        {
          id: 'plan-1',
          label: 'Plan A Edited',
          reason: 'Hook',
          transition: 'crossfade',
          segments: [
            { start_sec: 1, end_sec: 8, role: 'Hook', note: 'A' },
            { start_sec: 12, end_sec: 19, role: 'Peak', note: 'B' },
          ],
        },
      ],
      selectedMontageId: 'plan-1',
      selectedPresetId: 'clip-2',
      montageTransition: 'crossfade',
    };

    stack = pushStudioHistory(stack, before);
    // Mutating original input after push must not corrupt history.
    before.montagePlans![0].segments[0].role = 'Mutated';

    const undone = undoStudioHistory(stack, after);
    assert.equal(undone.restored?.montagePlans?.[0]?.label, 'Plan A');
    assert.equal(undone.restored?.montagePlans?.[0]?.segments[0]?.role, 'Hook');
    assert.equal(undone.restored?.selectedPresetId, 'clip-1');
    assert.equal(undone.restored?.montageTransition, 'cut');

    const redone = redoStudioHistory(undone.stack, undone.restored!);
    assert.equal(redone.restored?.montagePlans?.[0]?.segments.length, 2);
    assert.equal(redone.restored?.selectedPresetId, 'clip-2');
    assert.equal(redone.restored?.montageTransition, 'crossfade');
  });
});

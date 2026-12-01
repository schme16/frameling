// @vitest-environment jsdom
// The Edit menu and the palette say which step Undo and Redo would take (src/core/commands.ts), and plain "Undo" and "Redo" when there is none.
import { beforeEach, describe, expect, it } from 'vitest';
import '../src/core/commands';
import { commandLabel, getCommand } from '../src/core/registry';
import { resetStore } from '../src/core/store';
import { paletteItems } from '../src/ui/palette';
import { newDoc } from '../src/core/doc';

describe('Undo and Redo say what they take', () => {
  beforeEach(() => {
    resetStore(newDoc({ animated: true }));
  });

  it('are plain with nothing to undo or redo', () => {
    expect(commandLabel(getCommand('edit.undo')!)).toBe('Undo');
    expect(commandLabel(getCommand('edit.redo')!)).toBe('Redo');
  });

  it('name the step, live', () => {
    const s = resetStore(newDoc({ animated: true }));
    s.update('Draw stroke', (d) => void (d.name = 'One'));
    expect(commandLabel(getCommand('edit.undo')!)).toBe('Undo Draw stroke');
    s.update('Move layer', (d) => void (d.name = 'Two'));
    expect(commandLabel(getCommand('edit.undo')!)).toBe('Undo Move layer');
    s.undo();
    expect(commandLabel(getCommand('edit.undo')!)).toBe('Undo Draw stroke');
    expect(commandLabel(getCommand('edit.redo')!)).toBe('Redo Move layer');
    s.undo();
    expect(commandLabel(getCommand('edit.undo')!)).toBe('Undo');
  });

  it('show in the palette rows too', () => {
    const s = resetStore(newDoc({ animated: true }));
    s.update('Draw stroke', (d) => void (d.name = 'One'));
    const row = paletteItems().find((i) => i.kind === 'command' && i.id === 'edit.undo');
    expect(row?.label).toBe('Undo Draw stroke');
  });

  it('keep the registered label for commands that say nothing live', () => {
    expect(commandLabel(getCommand('edit.copy') ?? { label: 'Copy' })).toBe('Copy');
  });
});

describe('the tooltip on an Undo button', () => {
  it('names the step too', async () => {
    const { tipFor } = await import('../src/ui/Tooltips');
    const s = resetStore(newDoc({ animated: true }));
    s.update('Draw stroke', (d) => void (d.name = 'One'));
    const el = document.createElement('button');
    el.setAttribute('data-command', 'edit.undo');
    expect(tipFor(el)?.title).toBe('Undo Draw stroke');
  });
});

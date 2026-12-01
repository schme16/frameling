import { vi } from 'vitest';

/**
 * The app as the window loads it, for the goldens that list what the app registers: a fresh module graph (the test setup
 * file registers things in its own order), the renderer's own imports in the renderer's order, and the welcome screen the
 * window loads a moment later. So lists come out in the order a person sees them (Preferences > Behaviour starts at Drawing,
 * not Export), and the question the welcome screen asks is in. Call it before the first import of anything else.
 */
export async function loadRealApp(): Promise<void> {
  vi.resetModules();
  await import('../../src/renderer/features');
  await import('../../src/renderer/App');
  await import('../../src/renderer/debug');
  await import('../../src/ui/Welcome');
}

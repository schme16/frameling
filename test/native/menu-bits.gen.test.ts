/**
 * Reference runs for two small pieces of the native menu bar: the safe triangle a submenu holds open for (`hoverIntent.ts`) and how
 * many menus fit before the rest fold into More (`menuFold.ts`). Written into native/goldens/shell/menu-bits.json.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/menu-bits.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, it } from 'vitest';
import { headingTo, HOVER_GRACE, HOVER_STEP } from '../../src/ui/hoverIntent';
import { menusThatFit } from '../../src/ui/menuFold';

const OUT = join(__dirname, '../../native/goldens/shell');
const run = process.env.NATIVE_GOLDENS === '1';

function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

describe.skipIf(!run)('menu bits goldens', () => {
  it('writes them', () => {
    const r = rng(41);
    const heading = [];
    for (let i = 0; i < 3000; i++) {
      const box = { left: Math.round(r() * 400), top: Math.round(r() * 300), right: 0, bottom: 0 };
      box.right = box.left + 80 + Math.round(r() * 200);
      box.bottom = box.top + 40 + Math.round(r() * 300);
      const pt = () => ({ x: Math.round(r() * 700) - 50, y: Math.round(r() * 600) - 50 });
      const prev = i % 17 === 0 ? null : pt();
      let now = i % 19 === 0 ? null : pt();
      if (prev && now && i % 7 === 0) now = { ...prev };
      const pad = i % 5 === 0 ? 0 : i % 5 === 1 ? 12 : undefined;
      const b = i % 23 === 0 ? null : box;
      heading.push({ prev, now, box: b, pad: pad ?? null, out: headingTo(prev, now, b, pad) });
    }
    // Paths aimed at the box from either side, some on target and some off.
    for (let i = 0; i < 1500; i++) {
      const box = { left: 200 + Math.round(r() * 100), top: 100 + Math.round(r() * 100), right: 0, bottom: 0 };
      box.right = box.left + 120 + Math.round(r() * 100);
      box.bottom = box.top + 60 + Math.round(r() * 200);
      const fromLeft = i % 2 === 0;
      const now = { x: fromLeft ? box.left - 10 - Math.round(r() * 100) : box.right + 10 + Math.round(r() * 100), y: box.top - 40 + Math.round(r() * (box.bottom - box.top + 80)) };
      const aim = { x: fromLeft ? box.left : box.right, y: box.top - 30 + Math.round(r() * (box.bottom - box.top + 60)) };
      const k = 0.05 + r() * 0.5;
      const prev = { x: Math.round(now.x - (aim.x - now.x) * k), y: Math.round(now.y - (aim.y - now.y) * k) };
      heading.push({ prev, now, box, pad: null, out: headingTo(prev, now, box) });
    }
    const fit = [];
    for (let i = 0; i < 1500; i++) {
      const n = Math.floor(r() * 12);
      const widths = Array.from({ length: n }, () => 30 + Math.round(r() * 70));
      const room = Math.round(r() * 900);
      const more = 40 + Math.round(r() * 40);
      const gap = Math.floor(r() * 5);
      fit.push({ widths, room, more, gap, out: menusThatFit(widths, room, more, gap) });
    }
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, 'menu-bits.json'), JSON.stringify({ heading, fit, grace: HOVER_GRACE, step: HOVER_STEP }) + '\n');
  });
});

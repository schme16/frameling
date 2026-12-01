// Stand-ins for the main process, for scripts/native/files-ab.py: a recent list, kept drawings and left-over work from a fixture file
// (FILES_AB_FIXTURE, JSON), so the Electron screens show the same lists the native app is given. Used through SHOT_STUBS.
const fs = require('node:fs');

const fx = process.env.FILES_AB_FIXTURE ? JSON.parse(fs.readFileSync(process.env.FILES_AB_FIXTURE, 'utf8')) : { recent: [], kept: [], found: null };
const now = Date.now();
const recent = fx.recent.map((r) => ({ path: r.path, name: r.name, openedAt: now - r.agoMs }));
const kept = fx.kept.map((k) => ({ id: k.id, name: k.name, filePath: null, savedAt: now - k.savedAgoMs, keptAt: now - k.keptAgoMs, thumb: k.thumb }));

const tpl = new Map((fx.templates || []).map((t) => [t.id, t.path]));

module.exports = {
  'library:list': (_e, kind) => (kind === 'templates' ? [...tpl.keys()].map((id) => ({ id, size: 1, modified: 0 })) : []),
  'library:read': (_e, kind, id) => (kind === 'templates' && tpl.has(id) ? new Uint8Array(fs.readFileSync(tpl.get(id))) : null),
  'recent:list': () => recent,
  'recent:preview': (_e, p) => (fx.pictures[p] ? { state: 'picture', url: fx.pictures[p] } : { state: 'none' }),
  'autosave:listKept': () => kept,
  'autosave:read': () => (fx.found ? { bytes: new Uint8Array(fs.readFileSync(fx.found.path)), meta: { name: fx.found.name, filePath: null, docId: 'found' }, savedAt: now - fx.found.agoMs, fileModifiedAt: null } : null),
};

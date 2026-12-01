// What a plugin's worker has in the browser and QuickJS does not: `self`, events, timers, text encoding, and the port the prelude talks
// through. The Rust side (engine.rs) provides __send, __timer and __untimer. Everything the plugin can see besides the language itself is here.
(function (g) {
  'use strict';
  g.self = g;
  var listeners = {};
  g.addEventListener = function (type, fn) {
    (listeners[type] = listeners[type] || []).push(fn);
  };
  g.__fire = function (type, ev) {
    var l = listeners[type];
    if (!l) return;
    for (var i = 0; i < l.length; i++) {
      try {
        l[i](ev);
      } catch (e) {}
    }
  };
  var noop = function () {};
  g.console = { log: noop, info: noop, warn: noop, error: noop, debug: noop };

  // ---- timers
  var timers = new Map();
  var nextTimer = 1;
  function start(fn, ms, every, args) {
    var id = nextTimer++;
    ms = Math.max(0, Number(ms) || 0);
    timers.set(id, { fn: fn, args: args, every: every ? Math.max(1, ms) : 0 });
    g.__timer(id, ms);
    return id;
  }
  g.setTimeout = function (fn, ms) {
    return start(fn, ms, false, Array.prototype.slice.call(arguments, 2));
  };
  g.setInterval = function (fn, ms) {
    return start(fn, ms, true, Array.prototype.slice.call(arguments, 2));
  };
  g.clearTimeout = g.clearInterval = function (id) {
    if (timers.delete(id)) g.__untimer(id);
  };
  g.__runTimer = function (id) {
    var t = timers.get(id);
    if (!t) return;
    if (t.every) g.__timer(id, t.every);
    else timers.delete(id);
    try {
      if (typeof t.fn === 'function') t.fn.apply(null, t.args);
    } catch (e) {
      g.__fire('error', { error: e, message: String((e && e.message) || e), lineno: 0, preventDefault: noop });
    }
  };
  g.queueMicrotask = function (f) {
    Promise.resolve().then(f);
  };
  // A promise that was rejected and that nobody has caught by the time the plugin's code is idle is reported, as a browser's worker does.
  var rejected = new Map();
  g.__rejection = function (promise, reason, handled) {
    if (handled) rejected.delete(promise);
    else rejected.set(promise, reason);
  };
  g.__flush = function () {
    if (!rejected.size) return;
    var list = Array.from(rejected.values());
    rejected.clear();
    for (var i = 0; i < list.length; i++) g.__fire('unhandledrejection', { reason: list[i], preventDefault: noop });
  };

  // ---- text
  g.TextEncoder = function TextEncoder() {};
  g.TextEncoder.prototype.encoding = 'utf-8';
  g.TextEncoder.prototype.encode = function (s) {
    s = String(s === undefined ? '' : s);
    var out = [];
    for (var i = 0; i < s.length; i++) {
      var c = s.charCodeAt(i);
      if (c >= 0xd800 && c < 0xdc00 && i + 1 < s.length) {
        var d = s.charCodeAt(i + 1);
        if (d >= 0xdc00 && d < 0xe000) {
          c = 0x10000 + ((c - 0xd800) << 10) + (d - 0xdc00);
          i++;
        }
      }
      if (c >= 0xd800 && c < 0xe000) c = 0xfffd;
      if (c < 0x80) out.push(c);
      else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 63));
      else if (c < 0x10000) out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
      else out.push(0xf0 | (c >> 18), 0x80 | ((c >> 12) & 63), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
    }
    return new Uint8Array(out);
  };
  g.TextDecoder = function TextDecoder() {};
  g.TextDecoder.prototype.encoding = 'utf-8';
  g.TextDecoder.prototype.decode = function (b) {
    if (!b) return '';
    var u = b instanceof ArrayBuffer ? new Uint8Array(b) : new Uint8Array(b.buffer, b.byteOffset, b.byteLength);
    var s = '';
    for (var i = 0; i < u.length; ) {
      var c = u[i++];
      var n = c < 0x80 ? 0 : c < 0xe0 ? 1 : c < 0xf0 ? 2 : 3;
      if (c >= 0x80) c = n === 1 ? c & 31 : n === 2 ? c & 15 : c & 7;
      for (var k = 0; k < n && i < u.length; k++) c = (c << 6) | (u[i++] & 63);
      s += c > 0xffff ? String.fromCharCode(0xd800 + ((c - 0x10000) >> 10), 0xdc00 + ((c - 0x10000) & 1023)) : String.fromCharCode(c);
    }
    return s;
  };

  // ---- the port: messages out and in as JSON, with binary data on the side
  var KINDS = ['Uint8Array', 'Uint8ClampedArray', 'Int8Array', 'Uint16Array', 'Int16Array', 'Uint32Array', 'Int32Array', 'Float32Array', 'Float64Array', 'ArrayBuffer'];
  function pack(v) {
    var bufs = [];
    var json = JSON.stringify(v, function (k, x) {
      if (x && typeof x === 'object') {
        if (x instanceof ArrayBuffer) {
          bufs.push(new Uint8Array(x));
          return { $bytes: bufs.length - 1, t: 'ArrayBuffer' };
        }
        if (ArrayBuffer.isView(x)) {
          bufs.push(new Uint8Array(x.buffer, x.byteOffset, x.byteLength));
          var name = x.constructor && x.constructor.name;
          return { $bytes: bufs.length - 1, t: KINDS.indexOf(name) >= 0 ? name : 'Uint8Array' };
        }
      }
      return x;
    });
    return [json === undefined ? 'null' : json, bufs];
  }
  function unpack(json, bufs) {
    return JSON.parse(json, function (k, v) {
      if (v && typeof v === 'object' && typeof v.$buf === 'number') {
        var b = bufs[v.$buf];
        if (v.t === 'ArrayBuffer' || !g[v.t]) return b;
        return new g[v.t](b);
      }
      return v;
    });
  }
  var port = {
    onmessage: null,
    postMessage: function (m) {
      var p = pack(m);
      g.__send(p[0], p[1]);
    },
    close: noop,
  };
  g.__deliver = function (json, bufs) {
    var m = unpack(json, bufs);
    if (port.onmessage) port.onmessage({ data: m });
  };
  g.__boot = function (json) {
    g.self.onmessage({ data: JSON.parse(json), ports: [port] });
  };
})(globalThis);

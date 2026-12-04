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

  // ---- fetch: only for a plugin that was allowed the internet (the prelude takes it away from the others). The request is made by the host,
  // which reaches only the https sites the plugin listed. What comes back is a Response with the parts a plugin uses.
  var fetching = new Map();
  var nextFetch = 1;
  function Headers(init) {
    this.map = {};
    var self = this;
    if (init instanceof Headers) init = init.entries();
    if (Array.isArray(init)) init.forEach(function (p) { self.append(p[0], p[1]); });
    else if (init && typeof init === 'object') Object.keys(init).forEach(function (k) { self.append(k, init[k]); });
  }
  Headers.prototype.append = function (k, v) {
    k = String(k).toLowerCase();
    this.map[k] = this.map[k] === undefined ? String(v) : this.map[k] + ', ' + String(v);
  };
  Headers.prototype.set = function (k, v) { this.map[String(k).toLowerCase()] = String(v); };
  Headers.prototype.get = function (k) { var v = this.map[String(k).toLowerCase()]; return v === undefined ? null : v; };
  Headers.prototype.has = function (k) { return this.map[String(k).toLowerCase()] !== undefined; };
  Headers.prototype.delete = function (k) { delete this.map[String(k).toLowerCase()]; };
  Headers.prototype.entries = function () { var m = this.map; return Object.keys(m).sort().map(function (k) { return [k, m[k]]; }); };
  Headers.prototype.forEach = function (fn, that) { this.entries().forEach(function (p) { fn.call(that, p[1], p[0]); }); };
  Headers.prototype.keys = function () { return this.entries().map(function (p) { return p[0]; }); };
  Headers.prototype.values = function () { return this.entries().map(function (p) { return p[1]; }); };
  g.Headers = Headers;

  function Response(body, init) {
    init = init || {};
    this._body = body === undefined || body === null ? new ArrayBuffer(0) : typeof body === 'string' ? g.TextEncoder.prototype.encode.call(null, body).buffer : body instanceof ArrayBuffer ? body : ArrayBuffer.isView(body) ? body.buffer.slice(body.byteOffset, body.byteOffset + body.byteLength) : g.TextEncoder.prototype.encode.call(null, String(body)).buffer;
    this.status = init.status === undefined ? 200 : init.status;
    this.statusText = init.statusText || '';
    this.url = init.url || '';
    this.headers = new Headers(init.headers);
    this.ok = this.status >= 200 && this.status < 300;
    this.redirected = false;
    this.type = 'basic';
    this.bodyUsed = false;
  }
  Response.prototype._take = function () {
    if (this.bodyUsed) return Promise.reject(new TypeError('Body has already been consumed.'));
    this.bodyUsed = true;
    return Promise.resolve(this._body);
  };
  Response.prototype.arrayBuffer = function () { return this._take(); };
  Response.prototype.text = function () { return this._take().then(function (b) { return g.TextDecoder.prototype.decode.call(null, b); }); };
  Response.prototype.json = function () { return this.text().then(function (t) { return JSON.parse(t); }); };
  Response.prototype.clone = function () {
    if (this.bodyUsed) throw new TypeError('Body has already been consumed.');
    return new Response(this._body.slice(0), { status: this.status, statusText: this.statusText, url: this.url, headers: this.headers });
  };
  g.Response = Response;

  g.fetch = function fetch(input, init) {
    return new Promise(function (resolve, reject) {
      try {
        init = init || {};
        var url = typeof input === 'string' ? input : input && input.url ? input.url : String(input);
        var method = String(init.method || (input && input.method) || 'GET').toUpperCase();
        var headers = new Headers(init.headers || (input && input.headers));
        var body = init.body;
        if (body !== undefined && body !== null && (method === 'GET' || method === 'HEAD')) throw new TypeError('Request with GET/HEAD method cannot have body.');
        var bytes;
        if (typeof body === 'string') {
          bytes = g.TextEncoder.prototype.encode.call(null, body);
          if (!headers.has('content-type')) headers.set('content-type', 'text/plain;charset=UTF-8');
        } else if (body instanceof ArrayBuffer) bytes = new Uint8Array(body);
        else if (ArrayBuffer.isView(body)) bytes = new Uint8Array(body.buffer, body.byteOffset, body.byteLength);
        else if (body !== undefined && body !== null) {
          bytes = g.TextEncoder.prototype.encode.call(null, String(body));
        }
        var id = nextFetch++;
        fetching.set(id, { resolve: resolve, reject: reject });
        var sent = g.__fetch(id, JSON.stringify({ url: url, method: method, headers: headers.entries() }), bytes);
        if (!sent) {
          fetching.delete(id);
          reject(new TypeError('Failed to fetch'));
        }
      } catch (e) {
        reject(e instanceof TypeError ? e : new TypeError(String((e && e.message) || e)));
      }
    });
  };
  g.__fetched = function (id, ok, head, body) {
    var p = fetching.get(id);
    if (!p) return;
    fetching.delete(id);
    if (!ok) return p.reject(new TypeError('Failed to fetch'));
    var h = JSON.parse(head);
    p.resolve(new Response(body, { status: h.status, statusText: h.statusText, url: h.url, headers: h.headers }));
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

(function () {
  'use strict';
  var POLL_MS = 400;
  var FOREVER = { eat: 1, nuzzle: 1, holding: 1, think: 1 };
  var FALLBACK = { eat: 'talk', nuzzle: 'idle', hop: 'cheer', holding: 'draw' };
  var $ = function (id) { return document.getElementById(id); };
  var el = { chips: $('chips'), banner: $('banner'), bannerText: $('bannerText'), bannerBar: $('bannerBar'), count: $('count'), countN: $('countN'), countT: $('countT'), vote: $('vote'), voteQ: $('voteQ'), voteList: $('voteList'), voteFoot: $('voteFoot'), quill: $('quill'), sprite: $('sprite'), bubble: $('bubble'), prompt: $('prompt'), promptText: $('promptText'), timer: $('timer'), timerLabel: $('timerLabel'), timerText: $('timerText'), timerSplits: $('timerSplits') };
  var skew = 0;
  var state = null;
  var sheet = null;
  var quillId = null;
  var promptId = null;
  var play = null;
  var raf = 0;

  function now() { return Date.now() + skew; }

  // Fades a block in or out. Out, it is taken off the page after the fade, so an idle overlay has nothing on it at all.
  function toggle(node, on) {
    if (on) {
      if (node._t) { clearTimeout(node._t); node._t = 0; }
      if (node.classList.contains('gone')) { node.classList.remove('gone'); void node.offsetWidth; }
      node.classList.add('show');
    } else if (node.classList.contains('show')) {
      node.classList.remove('show');
      node._t = setTimeout(function () { node.classList.add('gone'); node._t = 0; }, 400);
    }
  }
  function say(node, text) { if (node.textContent !== text) node.textContent = text; }
  function clock(ms) {
    var s = Math.max(0, Math.ceil(ms / 1000));
    return s >= 60 ? Math.floor(s / 60) + ':' + ('0' + (s % 60)).slice(-2) : String(s);
  }

  function timeLeft(ms) { var c = clock(ms); return c.indexOf(':') >= 0 ? c : c + 's'; }

  function wear(theme) {
    var r = document.documentElement;
    if (!theme) { r.classList.remove('light'); return; }
    r.style.setProperty('--text', theme.text);
    r.style.setProperty('--raised', theme.raised);
    r.style.setProperty('--accent', theme.accent);
    r.style.setProperty('--line', theme.line);
    r.classList.toggle('light', !theme.dark);
  }

  // ---- Quill: the same sprite sheet the app uses, played from its frame list.
  function scale() { return Math.max(2, Math.round(window.innerHeight / 270)); }
  function pick(name) { return sheet.anims[name] ? name : (FALLBACK[name] && sheet.anims[FALLBACK[name]] ? FALLBACK[name] : 'idle'); }
  function start(name) {
    if (!sheet) return;
    var n = pick(name);
    play = { name: n, a: sheet.anims[n], t0: performance.now(), forever: !!FOREVER[name] };
  }
  function drawFrame() {
    raf = 0;
    if (!sheet || !play || !el.quill.classList.contains('show')) return;
    var t = performance.now() - play.t0, a = play.a, total = 0, i;
    for (i = 0; i < a.frames.length; i++) total += a.frames[i].ms;
    if (t >= total && !(play.forever && a.loop)) {
      if (play.forever) { t = total - 1; }
      else { play = { name: 'idle', a: sheet.anims.idle, t0: performance.now(), forever: true }; a = play.a; t = 0; total = 0; for (i = 0; i < a.frames.length; i++) total += a.frames[i].ms; }
    }
    var local = a.loop ? t % total : Math.min(t, total - 1), acc = 0, f = a.frames[a.frames.length - 1];
    for (i = 0; i < a.frames.length; i++) { acc += a.frames[i].ms; if (local < acc) { f = a.frames[i]; break; } }
    var k = scale();
    el.sprite.style.backgroundPosition = (-f.x * k) + 'px ' + (-f.y * k) + 'px';
    raf = requestAnimationFrame(drawFrame);
  }
  function sizeSprite() {
    if (!sheet) return;
    var k = scale();
    el.sprite.style.width = (sheet.frameW * k) + 'px';
    el.sprite.style.height = (sheet.frameH * k) + 'px';
    el.sprite.style.backgroundSize = (sheet.width * k) + 'px ' + (sheet.height * k) + 'px';
  }
  function loadSheet() {
    fetch('quill.json', { cache: 'no-store' }).then(function (r) { return r.ok ? r.json() : null; }).then(function (meta) {
      if (!meta || !meta.anims || !meta.anims.idle) return;
      var img = new Image();
      img.onload = function () {
        sheet = { frameW: meta.frameW, frameH: meta.frameH, anims: meta.anims, width: img.naturalWidth, height: img.naturalHeight };
        el.sprite.style.backgroundImage = 'url("quill.png")';
        sizeSprite();
        paint();
      };
      img.src = 'quill.png';
    }).catch(function () { /* No Quill here: the words still show, he does not. */ });
  }

  // ---- Drawing what the state says, at the moment it is asked (a few times a second, and on every poll).
  function paint() {
    var t = now();
    var s = state;
    var q = s && s.quill && s.quill.until > t ? s.quill : null;
    var showQuill = !!q && (!!sheet || !!q.words);
    if (q) {
      if (q.id !== quillId) {
        quillId = q.id;
        start(q.anim);
        el.bubble.classList.remove('sign');
        if (q.sign) el.bubble.classList.add('sign');
      }
      say(el.bubble, q.words);
      el.sprite.style.display = sheet ? '' : 'none';
    } else {
      quillId = null;
    }
    toggle(el.quill, showQuill);
    if (showQuill && !raf) raf = requestAnimationFrame(drawFrame);

    var b = s && s.banner && s.banner.endsAt > t ? s.banner : null;
    if (b) {
      say(el.bannerText, b.text);
      var span = Math.max(1, b.endsAt - b.startedAt);
      el.bannerBar.style.transform = 'scaleX(' + Math.max(0, Math.min(1, (b.endsAt - t) / span)) + ')';
    }
    toggle(el.banner, !!b);

    var c = s && s.countdown && s.countdown.until > t ? s.countdown : null;
    if (c) {
      var over = c.over || c.endsAt <= t;
      say(el.countN, over ? 'Time!' : clock(c.endsAt - t));
      say(el.countT, c.text);
      el.count.classList.toggle('over', over);
      el.count.classList.toggle('low', !over && c.endsAt - t <= 5000);
    }
    toggle(el.count, !!c);

    var chips = s ? s.chips.filter(function (x) { return x.endsAt > t; }) : [];
    while (el.chips.children.length > chips.length) el.chips.removeChild(el.chips.lastChild);
    chips.forEach(function (x, i) {
      var node = el.chips.children[i];
      if (!node) {
        node = document.createElement('div');
        node.className = 'chip';
        node.appendChild(document.createElement('span'));
        node.appendChild(document.createElement('b'));
        el.chips.appendChild(node);
      }
      say(node.firstChild, x.label);
      say(node.lastChild, Math.max(0, Math.ceil((x.endsAt - t) / 1000)) + 's');
    });

    var p = s && s.prompt ? s.prompt : null;
    if (p) {
      say(el.promptText, p.text);
      if (p.id !== promptId) {
        promptId = p.id;
        el.prompt.classList.remove('pop');
        void el.prompt.offsetWidth;
        el.prompt.classList.add('pop');
      }
    } else {
      promptId = null;
    }
    toggle(el.prompt, !!p);

    var tm = s && s.timer ? s.timer : null;
    if (tm) paintTimer(tm);
    toggle(el.timer, !!tm);

    var v = s && s.vote ? s.vote : null;
    if (v) paintVote(v, t);
    toggle(el.vote, !!v);
  }

  function paintTimer(tm) {
    say(el.timerLabel, tm.label || tm.kind);
    say(el.timerText, tm.text);
    el.timer.classList.toggle('paused', !tm.running);
    var list = tm.splits || [];
    while (el.timerSplits.children.length > list.length) el.timerSplits.removeChild(el.timerSplits.lastChild);
    list.forEach(function (x, i) {
      var node = el.timerSplits.children[i];
      if (!node) {
        node = document.createElement('li');
        node.appendChild(document.createElement('span'));
        node.appendChild(document.createElement('i'));
        node.appendChild(document.createElement('b'));
        el.timerSplits.appendChild(node);
      }
      say(node.children[0], x.name);
      say(node.children[1], x.delta || '');
      say(node.children[2], x.time);
      node.classList.toggle('gold', !!x.gold);
      node.classList.toggle('ahead', !!x.delta && x.delta.charAt(0) === '-');
    });
  }

  function paintVote(v, t) {
    say(el.voteQ, v.question);
    var total = 0;
    v.options.forEach(function (o) { total += o.votes; });
    while (el.voteList.children.length > v.options.length) el.voteList.removeChild(el.voteList.lastChild);
    v.options.forEach(function (o, i) {
      var node = el.voteList.children[i];
      if (!node) {
        node = document.createElement('li');
        node.appendChild(document.createElement('i'));
        node.appendChild(document.createElement('span'));
        node.appendChild(document.createElement('b'));
        el.voteList.appendChild(node);
      }
      node.firstChild.style.width = (total ? Math.round((o.votes / total) * 100) : 0) + '%';
      say(node.children[1], o.label);
      say(node.lastChild, String(o.votes));
      node.classList.toggle('win', v.status === 'ended' && v.winner === i);
    });
    var foot = v.status === 'ended' ? (v.winner >= 0 ? 'Result: ' + v.options[v.winner].label + ' wins' : 'Result') : (v.endsAt ? timeLeft(v.endsAt - t) + ' left' : 'Voting is open');
    say(el.voteFoot, foot);
  }

  // ---- Asking.
  var failing = false;
  function poll() {
    fetch('state', { cache: 'no-store', credentials: 'omit' })
      .then(function (r) { return r.ok ? r.json() : Promise.reject(new Error('no')); })
      .then(function (j) {
        failing = false;
        skew = (typeof j.now === 'number' ? j.now : Date.now()) - Date.now();
        state = j.state || null;
        wear(state && state.theme);
        paint();
      })
      .catch(function () {
        // The app is not there (the door is closed, or Frameling is not running): show nothing, and keep trying quietly.
        failing = true;
        state = null;
        paint();
      })
      .then(function () { setTimeout(poll, failing ? 2000 : POLL_MS); });
  }

  window.addEventListener('resize', sizeSprite);
  setInterval(paint, 100);
  loadSheet();
  poll();
})();

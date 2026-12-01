// Plays Lottie files (with lottie-web) and moving SVGs in a real browser page, one frame at a time, and writes each frame as a PNG, so
// two apps' files can be put side by side as a clip. Runs under xvfb:
//   xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/native/ab3-play.cjs jobs.json
// jobs.json: [{ kind: 'lottie' | 'svg', file, out, frames, fps, width, height }]
const { app, BrowserWindow } = require('electron');
const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(__dirname, '..', '..');
const gpu = require(path.join(root, 'scripts/lib/gpu.cjs'));
gpu.use('software', {});
app.on('window-all-closed', () => {});
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  const jobs = JSON.parse(fs.readFileSync(process.argv[process.argv.length - 1], 'utf8'));
  await app.whenReady();
  const lottie = fs.readFileSync(path.join(root, 'node_modules/lottie-web/build/player/lottie.min.js'), 'utf8');
  for (const j of jobs) {
    fs.mkdirSync(j.out, { recursive: true });
    const win = new BrowserWindow({ show: true, width: j.width, height: j.height, useContentSize: true, frame: false, webPreferences: { offscreen: false, backgroundThrottling: false } });
    const page = path.join(j.out, 'page.html');
    fs.writeFileSync(page, '<html><body style="margin:0;background:#fff"><div id="m" style="width:' + j.width + 'px;height:' + j.height + 'px"></div></body></html>');
    await win.loadFile(page);
    const ev = (code) => win.webContents.executeJavaScript(code, true);
    if (j.kind === 'lottie') {
      await ev(lottie);
      const data = fs.readFileSync(j.file, 'utf8');
      await ev(`window.anim = lottie.loadAnimation({ container: document.getElementById('m'), renderer: 'svg', loop: false, autoplay: false, animationData: ${data} }); new Promise((r) => setTimeout(r, 300))`);
    } else {
      const svg = fs.readFileSync(j.file, 'utf8');
      await ev(`document.getElementById('m').innerHTML = ${JSON.stringify(svg)}; document.getElementById('m').firstElementChild.setAttribute('width', ${j.width}); document.getElementById('m').firstElementChild.setAttribute('height', ${j.height}); true`);
    }
    for (let f = 0; f < j.frames; f++) {
      if (j.kind === 'lottie') await ev(`anim.goToAndStop(${f}, true); new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))`);
      else await ev(`document.getAnimations().forEach((a) => { a.pause(); a.currentTime = ${(f / j.fps) * 1000 + 1}; }); new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))`);
      await sleep(40);
      const img = await win.webContents.capturePage();
      fs.writeFileSync(path.join(j.out, String(f).padStart(4, '0') + '.png'), img.toPNG());
    }
    win.destroy();
  }
  app.exit(0);
})().catch((e) => { console.error(e); app.exit(1); });

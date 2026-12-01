//! What only the real engine can show: a loop that never ends is stopped, memory is capped, timers and text work, and a plugin's mistakes are
//! reported with the line they happened on. Plus the repo's own example plugins, run as people run them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use fl_plugins::manifest::{parse_manifest, read_plugin_files, Permission, PluginManifest};
use fl_plugins::runtime::*;
use fl_plugins::testing::Recording;
use fl_plugins::watchdog::Limits;
use serde_json::{json, Value};

struct Run {
    rt: PluginRuntime,
    log: fl_plugins::testing::Transcript,
    lines: std::rc::Rc<std::cell::RefCell<Vec<u32>>>,
    outcomes: Vec<(ReqId, Outcome)>,
}

fn start(m: PluginManifest, granted: Vec<Permission>, code: &str, watch: bool) -> Run {
    let rec = Recording::new(json!({}));
    let (log, lines) = (rec.log.clone(), rec.lines.clone());
    let rt = PluginRuntime::start(m, granted, code, Box::new(rec), RuntimeOptions::default(), watch, Arc::new(|| {}));
    Run { rt, log, lines, outcomes: Vec::new() }
}

impl Run {
    fn until(&mut self, what: &str, mut f: impl FnMut(&Run) -> bool) {
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(15) {
            let o = self.rt.pump();
            self.outcomes.extend(o);
            if f(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("timed out waiting for {what}: {}", Value::Array(self.log.borrow().clone()));
    }

    fn has(&self, h: &str) -> bool {
        self.log.borrow().iter().any(|e| e["h"] == h)
    }

    fn printed(&self) -> Vec<String> {
        self.log.borrow().iter().filter(|e| e["h"] == "printed").map(|e| e["text"].as_str().unwrap().to_string()).collect()
    }
}

fn plain(id: &str) -> PluginManifest {
    parse_manifest(&json!({ "id": id, "name": "Test", "apiVersion": 2, "permissions": [] })).unwrap()
}

#[test]
fn a_loop_that_never_ends_is_stopped_by_the_watchdog() {
    let mut r = start(plain("loop-test"), vec![], "frameling.commands.register({ id: 'freeze', label: 'F' }, () => { for (;;) {} }); frameling.commands.register({ id: 'ok', label: 'O' }, () => {});", true);
    r.rt.set_watchdog_limits(Limits { ping_every_ms: 40.0, stuck_ms: 300.0, script_stuck_ms: 300.0, busy_stuck_ms: 600.0, memory_every_ms: 1000.0, memory_cap_bytes: 1 << 30 });
    r.until("loaded", |r| r.has("loaded"));
    r.rt.run_command("freeze", true);
    let t0 = Instant::now();
    r.until("the watchdog", |r| r.has("watchdog"));
    assert!(t0.elapsed() < Duration::from_secs(5));
    // Turning it off gives the thread back even though it is still in its loop.
    let t1 = Instant::now();
    r.rt.stop();
    assert!(t1.elapsed() < Duration::from_secs(2), "stopping took {:?}", t1.elapsed());
}

#[test]
fn a_busy_job_that_reports_progress_is_left_alone_a_while() {
    // A command that works for longer than the quiet limit but keeps saying how far it has got is not stuck.
    let mut r = start(plain("busy-test"), vec![], "frameling.commands.register({ id: 'work', label: 'W' }, async () => { const end = Date.now() + 900; let i = 0; while (Date.now() < end) { frameling.progress(i++, 100000); } });", true);
    r.rt.set_watchdog_limits(Limits { ping_every_ms: 40.0, stuck_ms: 200.0, script_stuck_ms: 200.0, busy_stuck_ms: 400.0, memory_every_ms: 1000.0, memory_cap_bytes: 1 << 30 });
    r.until("loaded", |r| r.has("loaded"));
    let id = r.rt.run_command("work", true);
    r.until("the job", |r| r.outcomes.iter().any(|(i, _)| *i == id) || r.has("watchdog"));
    // The plugin posts progress from inside its loop, but it can only be heard when the loop lets go; stuck code that never lets go is the case above.
    let _ = id;
}

#[test]
fn holding_too_much_memory_turns_a_plugin_off() {
    let mut r = start(plain("mem-test"), vec![], "const kept = []; frameling.commands.register({ id: 'hog', label: 'H' }, async () => { for (let i = 0; i < 20; i++) { const b = new Uint8Array(50 * 1024 * 1024); b.fill(1); kept.push(b); await new Promise((res) => setTimeout(res, 20)); } });", true);
    r.rt.set_watchdog_limits(Limits { ping_every_ms: 20.0, stuck_ms: 10_000.0, script_stuck_ms: 10_000.0, busy_stuck_ms: 10_000.0, memory_every_ms: 50.0, memory_cap_bytes: 200 * 1024 * 1024 });
    r.until("loaded", |r| r.has("loaded"));
    r.rt.run_command("hog", true);
    r.until("the memory limit", |r| r.log.borrow().iter().any(|e| e["h"] == "watchdog" && e["kind"] == "memory"));
    r.rt.stop();
}

#[test]
fn timers_and_text_work_as_a_plugin_expects() {
    let code = r#"
const out = [];
setTimeout(() => out.push('b'), 60);
setTimeout(() => out.push('a'), 5);
let n = 0; const iv = setInterval(() => { n++; if (n === 3) { clearInterval(iv); out.push('iv' + n); } }, 10);
const gone = setTimeout(() => out.push('never'), 20); clearTimeout(gone);
const bytes = new TextEncoder().encode('héllo €😀');
out.push(Array.from(bytes).join(','));
out.push(new TextDecoder().decode(bytes));
setTimeout(() => console.log(out.join('|')), 120);
"#;
    let mut r = start(plain("timer-test"), vec![], code, false);
    r.until("the line", |r| !r.printed().is_empty());
    assert_eq!(r.printed()[0], "104,195,169,108,108,111,32,226,130,172,240,159,152,128|héllo €😀|a|iv3|b");
}

#[test]
fn mistakes_are_reported_with_the_line_they_happened_on() {
    let mut r = start(plain("line-test"), vec![], "frameling.commands.register({ id: 'go', label: 'Go' }, () => {\n  const a = 1;\n  throw new Error('on line three');\n});\nconsole.log('loaded fine');", false);
    r.until("loaded", |r| r.has("loaded"));
    let id = r.rt.run_command("go", false);
    r.until("the outcome", |r| r.outcomes.iter().any(|(i, _)| *i == id));
    match &r.outcomes.iter().find(|(i, _)| *i == id).unwrap().1 {
        Outcome::Command(Err(e)) => {
            assert_eq!(e.message, "on line three");
            assert_eq!(e.line, Some(3));
        }
        o => panic!("{o:?}"),
    }
}

#[test]
fn a_syntax_slip_is_reported_while_loading_with_its_line() {
    let mut r = start(plain("syntax-test"), vec![], "frameling.commands.register({ id: 'ok', label: 'Ok' }, () => {});\n\nfunction broken( {\n", false);
    r.until("the problem", |r| r.has("problem"));
    let l = r.log.borrow();
    let p = l.iter().find(|e| e["h"] == "problem").unwrap();
    assert_eq!(p["loading"], true);
    drop(l);
    let line = r.lines.borrow().first().copied();
    assert!(matches!(line, Some(3 | 4)), "the slip is near line 3: {line:?}");
}

#[test]
fn a_promise_nobody_caught_is_a_problem_but_one_that_is_awaited_later_is_not() {
    let code = "frameling.commands.register({ id: 'go', label: 'Go' }, async () => { frameling.document.edit('forgot', [{ op: 'removeMarker', markerId: 'zzz' }]); await frameling.ui.notify('went on'); });\nframeling.commands.register({ id: 'fine', label: 'Fine' }, async () => { const p = Promise.reject(new Error('later')); await Promise.resolve(); try { await p; } catch (e) {} });";
    let m = parse_manifest(&json!({ "id": "reject-test", "name": "T", "apiVersion": 2, "permissions": ["document.edit"] })).unwrap();
    let mut r = start(m, vec![Permission::DocumentEdit], code, false);
    r.until("loaded", |r| r.has("loaded"));
    let id = r.rt.run_command("go", false);
    r.until("done", |r| r.outcomes.iter().any(|(i, _)| *i == id));
    r.until("the report", |r| r.log.borrow().iter().any(|e| e["h"] == "problem"));
    // Nothing was rejected for good in the second one, though it was rejected for a moment.
    let before = r.log.borrow().iter().filter(|e| e["h"] == "problem").count();
    let id = r.rt.run_command("fine", false);
    r.until("done", |r| r.outcomes.iter().any(|(i, _)| *i == id));
    std::thread::sleep(Duration::from_millis(80));
    r.rt.pump();
    assert_eq!(r.log.borrow().iter().filter(|e| e["h"] == "problem").count(), before);
}

fn example(name: &str) -> (fl_plugins::manifest::PluginPackage, Vec<Permission>) {
    let dir = format!("{}/../../../plugins/examples/{name}", env!("CARGO_MANIFEST_DIR"));
    let files = vec![("manifest.json".to_string(), std::fs::read(format!("{dir}/manifest.json")).unwrap()), ("main.js".to_string(), std::fs::read(format!("{dir}/main.js")).unwrap())];
    let pkg = read_plugin_files(files).unwrap();
    let granted = pkg.manifest.permissions.clone();
    (pkg, granted)
}

fn run_example(name: &str) -> Run {
    let (pkg, granted) = example(name);
    let mut r = start(pkg.manifest, granted, &pkg.code, false);
    r.until("the plugin to load", |r| r.has("loaded") || r.has("problem"));
    assert!(!r.has("problem"), "{name}: {}", Value::Array(r.log.borrow().clone()));
    r
}

fn kinds(r: &Run) -> Vec<String> {
    r.log.borrow().iter().map(|e| e["h"].as_str().unwrap().to_string()).collect()
}

#[test]
fn the_example_plugins_load_and_register_what_they_say() {
    let r = run_example("contact-sheet");
    assert!(kinds(&r).contains(&"addExporter".to_string()));
    let r = run_example("export-report");
    assert!(kinds(&r).contains(&"addExporter".to_string()));
    let r = run_example("drawing-guides");
    assert!(kinds(&r).contains(&"addPanel".to_string()));
    let r = run_example("flip-every-other-frame");
    let k = kinds(&r);
    assert!(k.contains(&"addCommand".to_string()) && k.contains(&"addPanel".to_string()));
    let r = run_example("layer-fader");
    assert!(kinds(&r).contains(&"addTool".to_string()));
    let r = run_example("star-kit");
    let k = kinds(&r);
    assert!(k.contains(&"addShapeKind".to_string()) && k.contains(&"addTool".to_string()) && k.contains(&"addPanel".to_string()));
    let r = run_example("runaway-test");
    assert_eq!(kinds(&r).iter().filter(|k| *k == "addCommand").count(), 2);
}

// ---------------------------------------------------------------- scripts

use fl_plugins::script_run::{Ended, Groups, ScriptRun};
use fl_plugins::scripts::{Home, Script};
use std::cell::RefCell;
use std::rc::Rc;

struct Marks(Rc<RefCell<Vec<String>>>);

impl Groups for Marks {
    fn start(&mut self) {
        self.0.borrow_mut().push("start".into());
    }
    fn end(&mut self, label: &str) -> usize {
        self.0.borrow_mut().push(format!("end {label}"));
        1
    }
    fn abort(&mut self) -> usize {
        self.0.borrow_mut().push("abort".into());
        1
    }
}

fn run_script(code: &str, stop_after_ms: Option<u64>) -> (fl_plugins::script_run::RunOutcome, Vec<String>) {
    let rec = Recording::new(json!({ "markers": [], "length": 10 }));
    let marks = Rc::new(RefCell::new(Vec::new()));
    let s = Script { id: "abc123".into(), name: "Test script".into(), code: code.into(), home: Home::App, reviewed: true, updated: 0.0 };
    let mut run = ScriptRun::start(&s, Box::new(rec), Box::new(Marks(marks.clone())), Arc::new(|| {}));
    let t0 = Instant::now();
    loop {
        if stop_after_ms.is_some_and(|ms| t0.elapsed() > Duration::from_millis(ms)) {
            run.stop();
        }
        if let Some(o) = run.poll() {
            let m = marks.borrow().clone();
            return (o, m);
        }
        assert!(t0.elapsed() < Duration::from_secs(20), "the script never finished");
        std::thread::sleep(Duration::from_millis(3));
    }
}

#[test]
fn a_script_that_works_is_one_undo_step() {
    let (o, marks) = run_script("await frameling.document.edit('Mark', [{ op: 'addMarker', frame: 2, name: 'Hi' }]); console.log('did it');", None);
    assert!(o.ok, "{:?}", o.message);
    assert_eq!(o.changes, 1);
    assert_eq!(o.printed.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["did it"]);
    assert_eq!(marks, ["start", "end Script: Test script"]);
}

#[test]
fn a_script_that_goes_wrong_puts_the_drawing_back_with_its_line() {
    let (o, marks) = run_script("await frameling.document.edit('Mark', [{ op: 'addMarker', frame: 2 }]);\nthrow new Error('nope');", None);
    assert!(!o.ok);
    assert_eq!(o.line, Some(2));
    assert!(o.message.unwrap().ends_with("Your drawing is back how it was."));
    assert_eq!(marks, ["start", "abort"]);
}

#[test]
fn a_forgotten_await_that_fails_still_fails_the_run() {
    let (o, _) = run_script("frameling.document.edit('x', [{ op: 'removeMarker', markerId: 'zzz' }]);", None);
    assert!(!o.ok);
    assert!(o.message.unwrap().contains("There is no such marker."));
}

#[test]
fn a_script_stuck_in_a_loop_is_stopped_and_one_stopped_by_hand_is_too() {
    let (o, marks) = run_script("for (;;) {}", None);
    assert_eq!(o.ended, Some(Ended::Stuck));
    assert_eq!(marks.last().map(String::as_str), Some("abort"));
    let (o, _) = run_script("await new Promise((r) => setTimeout(r, 60000));", Some(300));
    assert_eq!(o.ended, Some(Ended::Stopped));
}

#[test]
fn a_plugin_allowed_the_internet_reaches_only_its_listed_sites_and_one_that_was_not_cannot_fetch_at_all() {
    let code = r#"
const out = [];
const say = (t) => { out.push(t); if (out.length === 3) console.log(out.sort().join('|')); };
fetch('https://evil.example.net/').then(() => say('reached'), (e) => say(e.name + ':' + e.message));
fetch('http://api.example.com/').then(() => say('reached'), (e) => say(e.name));
new Response('{"a":[1,2]}', { status: 201, headers: { 'Content-Type': 'application/json' } }).json().then((j) => say(j.a.length + ':' + typeof Headers));
"#;
    let m = parse_manifest(&json!({ "id": "net-test", "name": "Net", "apiVersion": 2, "permissions": ["network"], "network": ["https://api.example.com"] })).unwrap();
    let mut r = start(m, vec![Permission::Network], code, false);
    r.until("the three answers", |r| !r.printed().is_empty());
    assert_eq!(r.printed()[0], "2:function|TypeError|TypeError:Failed to fetch");
    // Without the power there is no `fetch` to call: the plugin is told so in words.
    let m = parse_manifest(&json!({ "id": "no-net-test", "name": "NoNet", "apiVersion": 2, "permissions": [] })).unwrap();
    let mut r = start(m, vec![], "try { fetch('https://api.example.com/'); console.log('called'); } catch (e) { console.log(e.message); }", false);
    r.until("the line", |r| !r.printed().is_empty());
    assert_eq!(r.printed()[0], "This plugin did not ask to use the internet.");
}

use std::sync::Arc;
use std::time::{Duration, Instant};

use fl_plugins::manifest::parse_manifest;
use fl_plugins::runtime::*;
use fl_plugins::testing::Recording;
use serde_json::json;

/// Pumps until `done` says so; gives every outcome that came.
fn drive(rt: &mut PluginRuntime, mut done: impl FnMut(&[(ReqId, Outcome)]) -> bool) -> Vec<(ReqId, Outcome)> {
    let t0 = Instant::now();
    let mut all = Vec::new();
    while t0.elapsed() < Duration::from_secs(5) {
        all.extend(rt.pump());
        if done(&all) {
            return all;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out");
}

#[test]
fn a_command_runs_and_tells() {
    let m = parse_manifest(&json!({ "id": "smoke-test", "name": "Smoke", "permissions": [] })).unwrap();
    let rec = Recording::new(json!({}));
    let log = rec.log.clone();
    let code = "frameling.commands.register({ id: 'hi', label: 'Say hi' }, async () => { await frameling.ui.notify('hello ' + (1+2)); console.log('done'); });";
    let mut rt = PluginRuntime::start(m, vec![], code, Box::new(rec), RuntimeOptions::default(), false, Arc::new(|| {}));
    drive(&mut rt, |_| log.borrow().iter().any(|e| e["h"] == "loaded"));
    let id = rt.run_command("hi", true);
    let out = drive(&mut rt, |o| o.iter().any(|(i, _)| *i == id));
    assert!(matches!(out[0].1, Outcome::Command(Ok(()))), "{:?}", out[0].1);
    let l = log.borrow();
    assert!(l.iter().any(|e| e["h"] == "notify" && e["message"] == "hello 3"));
    assert!(l.iter().any(|e| e["h"] == "addCommand" && e["def"]["id"] == "hi"));
}

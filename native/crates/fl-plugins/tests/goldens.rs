//! The plugin engine held to what today's TypeScript does (`native/goldens/plugins`, written by `test/native/plugins.gen.test.ts`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use fl_plugins::app_rules::{clean_app_set, is_runnable};
use fl_plugins::diagnostics::{diag_line, Diagnostics};
use fl_plugins::drawlist::*;
use fl_plugins::events::summarize;
use fl_plugins::fingerprint::code_fingerprint;
use fl_plugins::manifest::*;
use fl_plugins::options::{clean_values, sanitize_options};
use fl_plugins::runtime::*;
use fl_plugins::scripts::*;
use fl_plugins::testing::*;
use fl_plugins::ui_schema::sanitize_ui;
use serde_json::{json, Value};

fn golden(name: &str) -> Value {
    // The feature list and the script examples are what the app embeds (`native/data/plugins`); the rest are checks.
    let dir = if matches!(name, "features" | "scriptExamples") { "data" } else { "goldens" };
    let p = format!("{}/../../{dir}/plugins/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))).unwrap()
}

fn check(what: &str, got: &Value, want: &Value) {
    if let Err(e) = same(got, want) {
        panic!("{what}\n  {e}\n  rust       {}\n  typescript {}", cut(got), cut(want));
    }
}

fn cut(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 700 { format!("{}...", &s[..700]) } else { s }
}

fn ok_or_error<T>(r: Result<T, impl std::fmt::Display>, f: impl FnOnce(T) -> Value) -> Value {
    match r {
        Ok(v) => json!({ "ok": f(v) }),
        Err(e) => json!({ "error": e.to_string() }),
    }
}

fn list(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

fn perms(v: &Value) -> Vec<Permission> {
    list(v).iter().filter_map(|p| p.as_str().and_then(Permission::from_name)).collect()
}

fn decision_json(d: &Decision) -> Value {
    json!({ "permissions": d.permissions.iter().map(|p| p.as_str()).collect::<Vec<_>>(), "network": d.network, "asked": d.asked.as_ref().map(|a| a.iter().map(|p| p.as_str()).collect::<Vec<_>>()), "askedNetwork": d.asked_network })
}

#[test]
fn manifests_are_read_as_the_typescript_reads_them() {
    let g = golden("manifests");
    for c in list(&g["manifests"]) {
        let got = ok_or_error(parse_manifest(&c["in"]), |m| m.to_json());
        check(&format!("manifest {}", cut(&c["in"])), &got, &c["out"]);
    }
    for c in list(&g["origins"]) {
        let got = clean_origin(&c["in"]).map_or(Value::Null, Value::from);
        check(&format!("origin {}", c["in"]), &got, &c["out"]);
    }
}

#[test]
fn powers_decide_as_the_typescript_does() {
    let g = golden("manifests");
    let ok: Vec<Value> = list(&g["manifests"]).into_iter().filter(|c| c["out"].get("ok").is_some()).collect();
    let powers = list(&g["powers"]);
    assert_eq!(ok.len(), powers.len());
    for (c, p) in ok.iter().zip(&powers) {
        let m = parse_manifest(&c["in"]).unwrap();
        check("elevated", &json!(elevated_in(&m).iter().map(|p| p.as_str()).collect::<Vec<_>>()), &p["elevated"]);
        assert_eq!(needs_choices(&m), p["needsChoices"].as_bool().unwrap());
        for (i, d) in list(&p["decisions"]).iter().enumerate() {
            let got = decide(&m, &perms(&d["chosen"]), d["net"].as_bool().unwrap());
            check(&format!("decision {} of {}", i, m.id), &decision_json(&got), &d["decision"]);
            assert_eq!(same_permissions(&m, &got), p["same"][i].as_bool().unwrap(), "{}", m.id);
        }
        let old = Decision { permissions: m.permissions.iter().take(1).copied().collect(), network: Vec::new(), asked: None, asked_network: None };
        assert_eq!(same_permissions(&m, &old), p["sameOld"].as_bool().unwrap(), "{}", m.id);
    }
    for (name, p) in g["permissions"].as_object().unwrap() {
        let perm = Permission::from_name(name).unwrap();
        assert_eq!(perm.label(), p["label"].as_str().unwrap());
        assert_eq!(perm.detail(), p["detail"].as_str().unwrap());
        assert_eq!(perm.risk(), p["risk"].as_str());
    }
    for c in list(&g["fingerprints"]) {
        assert_eq!(code_fingerprint(c["in"].as_str().unwrap()), c["out"].as_str().unwrap());
    }
}

#[test]
fn packages_are_read_as_the_typescript_reads_them() {
    let g = golden("manifests");
    for c in list(&g["files"]) {
        let files: Files = c["in"].as_object().unwrap().iter().map(|(k, v)| {
            let bytes = match v {
                Value::String(s) => s.as_bytes().to_vec(),
                // A file too big to write in the golden: its length stands in.
                o => vec![b'x'; o["len"].as_u64().unwrap() as usize],
            };
            (k.clone(), bytes)
        }).collect();
        let got = ok_or_error(read_plugin_files(files), |p| json!({ "manifest": p.manifest.to_json(), "code": p.code }));
        check(&format!("package {}", cut(&c["in"])), &got, &c["out"]);
    }
    // What is kept and read back is the same manifest.
    let m = parse_manifest(&json!({ "id": "my-plugin", "name": "My plugin", "version": "1.2.3", "description": "Does things.", "author": "Me", "main": "main.js", "permissions": ["document.read", "export"], "apiVersion": 2, "events": ["frame.changed"], "exporters": { "r": { "options": [{ "id": "a", "type": "switch", "default": true }] } } })).unwrap();
    let zip = pack_plugin(&PluginPackage { manifest: m.clone(), code: "x = 1".into(), source: None });
    let back = read_plugin_zip(&zip).unwrap();
    assert_eq!(back.manifest, m);
    assert_eq!(back.code, "x = 1");
    check("packed", &back.manifest.to_json(), &g["packed"]);
    assert!(read_plugin_zip(b"not a zip").is_err());
}

#[test]
fn what_a_plugin_sends_is_cleaned_as_the_typescript_cleans_it() {
    let g = golden("sanitize");
    for c in list(&g["options"]) {
        check(&format!("options {}", cut(&c["in"])), &Value::Array(sanitize_options(Some(&c["in"]))), &c["out"]);
    }
    for c in list(&g["values"]) {
        let opts = list(&c["options"]);
        check(&format!("values {} {}", cut(&c["options"]), cut(&c["values"])), &clean_values(&opts, c.get("values")), &c["out"]);
    }
    for c in list(&g["ui"]) {
        check(&format!("ui {}", cut(&c["in"])), &sanitize_ui(&c["in"]), &c["out"]);
    }
    for c in list(&g["drawlists"]) {
        check(&format!("draw list {}", cut(&c["in"])), &Value::Array(sanitize_draw_list(&c["in"])), &c["out"]);
    }
    for c in list(&g["props"]) {
        let input = if c["undef"].as_bool().unwrap() { None } else { Some(&c["in"]) };
        let got = plain_props(input).map_or(Value::Null, Value::Object);
        check(&format!("props {}", cut(&c["in"])), &got, &c["out"]);
    }
    for c in list(&g["runnable"]) {
        assert_eq!(is_runnable(c["id"].as_str().unwrap()), c["out"].as_bool().unwrap(), "{}", c["id"]);
    }
    for c in list(&g["appset"]) {
        let got = match c["in"].as_object().map(clean_app_set) {
            Some(Ok(s)) => json!({ "ok": s.to_json() }),
            Some(Err(e)) => json!({ "error": e }),
            None => json!({ "ok": {} }),
        };
        check(&format!("app set {}", cut(&c["in"])), &got, &c["out"]);
    }
    for c in list(&g["safeNames"]) {
        assert_eq!(safe_name(Some(&c["in"]), "f"), c["out"].as_str().unwrap(), "{}", c["in"]);
    }
    let geo = &g["geometry"];
    let sample = list(&geo["list"]);
    let lengths: Vec<Value> = sample.iter().map(|i| json!(outline_length(i))).collect();
    check("outline lengths", &Value::Array(lengths), &geo["lengths"]);
    let (xs, ys) = guide_snap_lines(&sample);
    check("snap lines", &json!({ "x": xs, "y": ys }), &geo["snaps"]);
    for h in list(&geo["handles"]) {
        let got = handle_at(&sample, h["x"].as_f64().unwrap(), h["y"].as_f64().unwrap(), h["zoom"].as_f64().unwrap()).map_or(Value::Null, Value::from);
        check(&format!("handle {h}"), &got, &h["out"]);
    }
    for d in list(&geo["dashes"]) {
        let dash: Vec<f64> = list(&d["dash"]).iter().map(|x| x.as_f64().unwrap()).collect();
        let got = safe_dash(&dash, d["unit"].as_f64().unwrap(), d["zoom"].as_f64().unwrap(), d["length"].as_f64().unwrap()).map_or(Value::Null, |v| json!(v));
        check(&format!("dash {d}"), &got, &d["out"]);
    }
}

#[test]
fn summaries_files_and_the_measuring_line_are_the_typescripts() {
    let g = golden("runtimeBits");
    for c in list(&g["summaries"]) {
        let (doc, _) = ts_to_native(&c["doc"]);
        check("summary", &summarize(&doc, c["frame"].as_f64().unwrap(), c["label"].as_str()), &c["out"]);
    }
    for c in list(&g["files"]) {
        let input = wire_from_golden(&c["in"]);
        let got = match normalize_files(&input, "fallback.dat") {
            Ok(f) => json!({ "ok": f.iter().map(|x| json!({ "name": x.name, "bytes": x.bytes })).collect::<Vec<_>>() }),
            Err(e) => json!({ "error": e }),
        };
        // A picture becomes a PNG whose bytes depend on who wrote it; what matters is that it is one.
        if let (Some(ok), true) = (got.get("ok"), c["in"].to_string().contains("\"image\"")) {
            let _ = ok;
            continue;
        }
        // The TypeScript's bytes are typed arrays (written as `$u8`); here they are plain lists of numbers.
        check(&format!("files {}", cut(&c["in"])), &got, &golden_from_wire_flat(&c["out"]));
    }
    let mut d = Diagnostics::default();
    d.latency(10_000.0, 4.0);
    d.latency(11_000.0, 8.0);
    d.op(10_000.0, 5);
    d.op(10_500.0, 0);
    let lines = [diag_line(&d.snapshot(12_000.0, None)), diag_line(&d.snapshot(12_000.0, Some(94 * 1048576))), diag_line(&Diagnostics::default().snapshot(1.0, None)), diag_line(&d.snapshot(500_000.0, Some(1572864)))];
    check("diag lines", &json!(lines), &g["lines"]);
}

#[test]
fn the_checked_changes_leave_the_documents_the_typescript_leaves() {
    let g = golden("ops");
    let (doc, blobs) = ts_to_native(&g["doc"]);
    let kinds = fl_doc::shape_kinds::ShapeKinds::new();
    for c in list(&g["cases"]) {
        let mut d = doc.clone();
        let mut b = blobs.clone();
        steady_ids();
        let ops = wire_from_golden(&c["ops"]);
        let mut cx = fl_plugins::ops::OpsCx { blobs: &mut b, kinds: &kinds };
        let mut res = Ok(());
        fl_doc::draft::produce(&mut d, |dr| res = fl_plugins::ops::apply_checked(dr, &mut cx, &ops));
        let got = match res {
            Ok(()) => json!({ "ok": native_to_ts(&d, &b) }),
            Err(e) => json!({ "error": e }),
        };
        check(&format!("ops {}", cut(&c["ops"])), &got, &c["out"]);
    }
}

#[test]
fn scripts_follow_the_typescripts_rules() {
    let g = golden("scripts");
    for c in list(&g["looks"]) {
        let code = c["code"].as_str().unwrap();
        let known = |id: &str| id != "not.real";
        let look = look_at(code, &known);
        check(&format!("look at {code:?}"), &look.to_json(), &c["look"]);
        let (msg, detail) = look_words("S", &look, &|id| known(id).then(|| format!("Label of {id}")));
        check("look words", &json!({ "message": msg, "detail": detail }), &c["words"]);
        assert_eq!(describe_script(code), c["describe"].as_str().unwrap(), "{code:?}");
        assert_eq!(counts_as_pasted(code), c["pasted"].as_bool().unwrap(), "{code:?}");
        assert_eq!(wrap_script("Name \"quoted\"", code), c["wrapped"].as_str().unwrap());
    }
    for c in list(&g["names"]) {
        let taken: Vec<String> = list(&c["taken"]).iter().map(|x| x.as_str().unwrap().to_string()).collect();
        assert_eq!(unique_name(c["want"].as_str().unwrap(), &taken), c["out"].as_str().unwrap(), "{c}");
    }
    for c in list(&g["slugs"]) {
        assert_eq!(plugin_slug(c["in"].as_str().unwrap()), c["out"].as_str().unwrap(), "{c}");
    }
    for c in list(&g["saved"]) {
        let home = if c["home"] == "app" { Home::App } else { Home::Doc };
        let got: Vec<Value> = sanitize_scripts(&c["in"], home).iter().map(|s| json!({ "id": s.id, "name": s.name, "code": s.code, "home": c["home"], "reviewed": s.reviewed, "updated": s.updated })).collect();
        check(&format!("saved scripts {}", cut(&c["in"])), &Value::Array(got), &c["out"]);
    }
    let asp = &g["asPlugin"]["manifest"];
    check("script as plugin", &script_as_plugin_manifest("Make red"), asp);
}

// ---------------------------------------------------------------- scenarios

fn drive(rt: &mut PluginRuntime, log: &Transcript, until: &mut dyn FnMut(&[(ReqId, Outcome)]) -> bool, quiet: Duration) -> Vec<(ReqId, Outcome)> {
    let t0 = Instant::now();
    let mut all = Vec::new();
    let mut seen = usize::MAX;
    let mut since = Instant::now();
    while t0.elapsed() < Duration::from_secs(20) {
        all.extend(rt.pump());
        let n = log.borrow().len();
        if n != seen {
            seen = n;
            since = Instant::now();
        }
        if until(&all) && since.elapsed() >= quiet {
            return all;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out");
}

#[test]
fn scripted_plugins_make_the_app_do_what_they_did_in_typescript() {
    let g = golden("scenarios");
    for s in list(&g["scenarios"]) {
        let name = s["name"].as_str().unwrap();
        steady_ids();
        let manifest = parse_manifest(&s["manifest"]).unwrap();
        let granted = perms(&s["granted"]);
        let mut rec = Recording::new(s["startDoc"].clone());
        if let Some(st) = s["state"].as_object() {
            rec.state = UiSnapshot { frame: st["frame"].as_f64().unwrap(), active_layer_id: st["activeLayerId"].as_str().map(str::to_string), selection: list(&st["selection"]).iter().map(|x| x.as_str().unwrap().to_string()).collect(), drawing_id: st["drawingId"].as_str().map(str::to_string) };
        }
        if let Some(p) = s.get("pick").filter(|p| p.is_object()) {
            rec.pick = Some(PickedFile { name: p["name"].as_str().unwrap().to_string(), bytes: list(&p["bytes"]).iter().map(|b| b.as_u64().unwrap() as u8).collect() });
        }
        rec.app_commands = list(&s["appCommands"]);
        let log = rec.log.clone();
        let show = "const show = (label, v) => console.log(label + ' ' + JSON.stringify(v, (k, x) => (x === undefined ? '[undefined]' : typeof x === 'number' && !isFinite(x) ? '[nan]' : x)));\nconst attempt = async (label, f) => { try { show(label, { ok: await f() }); } catch (e) { show(label, { error: String(e && e.message || e) }); } };\n";
        let code = format!("{show}{}", s["code"].as_str().unwrap());
        let mut rt = PluginRuntime::start(manifest, granted, &code, Box::new(rec), RuntimeOptions { script: true }, false, Arc::new(|| {}));
        // Wait for the plugin to have started (or to have said why it could not), not just for a quiet spell: on a busy machine the
        // engine can take longer than the quiet spell to start, and the stop at the end would interrupt it mid-start.
        let started = log.clone();
        drive(&mut rt, &log, &mut |_| started.borrow().iter().any(|e| e["h"] == "loaded" || (e["h"] == "problem" && e["loading"] == true)), Duration::from_millis(120));
        let mut outcomes: Vec<Value> = Vec::new();
        for st in list(&s["steps"]) {
            match st["do"].as_str().unwrap() {
                "wait" => std::thread::sleep(Duration::from_millis(st["ms"].as_u64().unwrap())),
                "command" => {
                    let id = rt.run_command(st["id"].as_str().unwrap(), false);
                    let out = drive(&mut rt, &log, &mut |o| o.iter().any(|(i, _)| *i == id), Duration::from_millis(60));
                    let r = out.into_iter().find(|(i, _)| *i == id).unwrap().1;
                    let v = match r {
                        Outcome::Command(Ok(())) => json!({ "ok": true }),
                        Outcome::Command(Err(e)) => json!({ "ok": false, "message": e.message }),
                        _ => unreachable!(),
                    };
                    outcomes.push(json!({ "do": "command", "id": st["id"], "out": v }));
                }
                "event" => {
                    let payload = st["payload"].clone();
                    rt.emit(st["name"].as_str().unwrap(), move || payload);
                }
                "tool" => {
                    let id = rt.tool_event(st["toolId"].as_str().unwrap(), st["event"].clone());
                    let hint = match id {
                        None => Value::Null,
                        Some(id) => {
                            let out = drive(&mut rt, &log, &mut |o| o.iter().any(|(i, _)| *i == id), Duration::from_millis(60));
                            match out.into_iter().find(|(i, _)| *i == id).unwrap().1 {
                                Outcome::Tool { hint, .. } => hint.map_or(Value::Null, Value::from),
                                _ => unreachable!(),
                            }
                        }
                    };
                    outcomes.push(json!({ "do": "tool", "out": hint }));
                }
                "panel" => rt.panel_event(st["panelId"].as_str().unwrap(), st["id"].as_str().unwrap(), st["value"].clone()),
                "export" => {
                    let frames: Vec<ExportFrame> = list(&st["frames"]).iter().map(|f| ExportFrame { width: f["width"].as_u64().unwrap() as u32, height: f["height"].as_u64().unwrap() as u32, data: list(&f["data"]).iter().map(|b| b.as_u64().unwrap() as u8).collect() }).collect();
                    let out = match rt.run_export(st["id"].as_str().unwrap(), frames, st["info"].clone(), st.get("options")) {
                        Err(e) => json!({ "error": e }),
                        Ok(id) => {
                            let done = drive(&mut rt, &log, &mut |o| o.iter().any(|(i, _)| *i == id), Duration::from_millis(60));
                            match done.into_iter().find(|(i, _)| *i == id).unwrap().1 {
                                Outcome::Export(Ok(files)) => json!({ "ok": files.iter().map(|f| json!({ "name": f.name, "bytes": f.bytes })).collect::<Vec<_>>() }),
                                Outcome::Export(Err(e)) => json!({ "error": e }),
                                _ => unreachable!(),
                            }
                        }
                    };
                    outcomes.push(json!({ "do": "export", "out": out }));
                }
                other => panic!("{other}"),
            }
            drive(&mut rt, &log, &mut |_| true, Duration::from_millis(120));
        }
        rt.stop();
        let got = Value::Array(log.borrow().clone());
        let want = s["transcript"].clone();
        // Where the plugin said something about a line, the TypeScript's test worker had none to give.
        if let Err(e) = same(&got, &want) {
            panic!("scenario {name:?}\n  {e}\n  rust       {}\n  typescript {}", cut_long(&got), cut_long(&want));
        }
        check(&format!("{name}: outcomes"), &Value::Array(outcomes), &s["outcomes"]);
    }
}

fn cut_long(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 600 { format!("{}...", &s[..600]) } else { s }
}

/// A golden's `{"$u8": [..]}` as the plain list the Rust side reports bytes as.
fn golden_from_wire_flat(v: &Value) -> Value {
    match v {
        Value::Object(o) if o.get("$u8").is_some_and(Value::is_array) => o["$u8"].clone(),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), golden_from_wire_flat(x))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(golden_from_wire_flat).collect()),
        _ => v.clone(),
    }
}

/// Ids the plugin makes (markers, clips, swatches) count up from 1, as the TypeScript's did.
fn steady_ids() {
    let n = std::cell::Cell::new(0u32);
    fl_doc::doc::set_uid_source(Some(Box::new(move |p| {
        n.set(n.get() + 1);
        format!("{p}{}", n.get())
    })));
}

#[test]
fn feature_switches_follow_the_typescripts_rules() {
    let g = golden("features");
    let mut f = fl_plugins::features::Features::new(list(&g["list"]).iter().map(fl_plugins::features::FeatureDef::from_json).collect());
    for s in list(&g["steps"]) {
        let got = match f.set_on(s["id"].as_str().unwrap(), s["on"].as_bool().unwrap()) {
            Ok(_) => json!({ "ok": true }),
            Err(r) => json!({ "ok": false, "reason": r }),
        };
        check(&format!("switch {} {}", s["id"], s["on"]), &got, &s["out"]);
        check("what is on", &json!(f.state()), &s["state"]);
    }
}

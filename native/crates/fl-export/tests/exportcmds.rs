//! The artboard atlas and the timelapse's maths held to today's TypeScript (`test/native/exportcmds.gen.test.ts`, goldens in
//! `native/goldens/exportcmds`).

use fl_export::artboard_atlas::{pack_artboard_atlas, ArtboardFrames, PackOptions};
use fl_export::lottie_build::base64_decode;
use fl_export::timelapse::*;
use fl_render::golden::Image;
use serde_json::Value;
use std::io::Read;

fn golden(name: &str) -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/exportcmds").join(format!("{name}.json.gz"));
    let mut s = Vec::new();
    flate2::read::GzDecoder::new(std::fs::read(path).unwrap().as_slice()).read_to_end(&mut s).unwrap();
    serde_json::from_slice(&s).unwrap()
}

fn img(v: &Value) -> Image {
    Image { width: v["width"].as_u64().unwrap() as u32, height: v["height"].as_u64().unwrap() as u32, rgba: base64_decode(v["pixels"].as_str().unwrap()) }
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[test]
fn the_artboard_atlas_is_todays() {
    let cases = golden("atlas");
    for case in cases.as_array().unwrap() {
        let label = case["label"].as_str().unwrap();
        let input = &case["input"];
        let sets: Vec<ArtboardFrames> = input["sets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| ArtboardFrames { name: s["name"].as_str().unwrap().into(), frames: s["frames"].as_array().unwrap().iter().map(img).collect(), clips: s["clips"].as_array().unwrap().clone(), fps: s["fps"].as_f64(), boxes: None, slices: vec![] })
            .collect();
        let o = &input["options"];
        let opts = PackOptions { fps: f(&o["fps"]), scale: f(&o["scale"]), trim: o["trim"].as_bool(), padding: o["padding"].as_u64().map(|p| p as u32), pot: o["pot"].as_bool().unwrap_or(false), max_side: o["maxSide"].as_u64().unwrap() as u32, image: o["image"].as_str().unwrap().into() };
        let got = pack_artboard_atlas(&sets, &opts);
        match (&got, case.get("problem")) {
            (Err(p), Some(want)) => assert_eq!(p, want.as_str().unwrap(), "{label}"),
            (Ok(p), None) => {
                let want = img(&case["image"]);
                assert_eq!((p.image.width, p.image.height), (want.width, want.height), "{label}: size");
                assert!(p.image.rgba == want.rgba, "{label}: pixels");
                assert_eq!(p.names, case["names"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_string()).collect::<Vec<_>>(), "{label}: names");
                assert_eq!(p.json, case["json"], "{label}: json");
            }
            _ => panic!("{label}: came out different (problem or not)"),
        }
    }
}

#[test]
fn the_timelapse_maths_is_todays() {
    let g = golden("timelapse");
    let c = &g["constants"];
    assert_eq!((MAX_SIDE as u64, MIN_SIDE as u64, MAX_PICTURES as u64), (c["MAX_SIDE"].as_u64().unwrap(), c["MIN_SIDE"].as_u64().unwrap(), c["MAX_PICTURES"].as_u64().unwrap()));
    assert_eq!(END_HOLD_SECONDS, f(&c["END_HOLD_SECONDS"]));
    assert_eq!(DEFAULT_LENGTH, c["DEFAULT_LENGTH"].as_str().unwrap());
    for (mine, want) in LENGTHS.iter().zip(c["lengths"].as_array().unwrap()) {
        assert_eq!((mine.id, mine.label, mine.seconds), (want["id"].as_str().unwrap(), want["label"].as_str().unwrap(), want["seconds"].as_f64()));
    }
    assert_eq!(c["limitsDisk"]["bytes"].as_u64().unwrap(), limits_for().bytes);

    for b in g["boxes"].as_array().unwrap() {
        let got = picture_box(f(&b["w"]), f(&b["h"]));
        assert_eq!((got.width as u64, got.height as u64, got.scale), (b["box"]["width"].as_u64().unwrap(), b["box"]["height"].as_u64().unwrap(), f(&b["box"]["scale"])), "box {b}");
    }
    for x in g["fits"].as_array().unwrap() {
        let a: Vec<f64> = x["in"].as_array().unwrap().iter().map(f).collect();
        let got = fit_in_box(a[0], a[1], a[2], a[3]);
        let want = &x["out"];
        assert_eq!((got.scale, got.x, got.y), (f(&want["scale"]), f(&want["x"]), f(&want["y"])), "fit {x}");
    }
    for w in g["whens"].as_array().unwrap() {
        let fa = &w["facts"];
        let facts = WhenFacts { changed: fa["changed"].as_bool().unwrap(), last_at: fa["lastAt"].as_f64(), now: f(&fa["now"]), gap_ms: f(&fa["gapMs"]), busy: fa["busy"].as_bool().unwrap(), paused: fa["paused"].as_bool().unwrap() };
        let want = &w["out"];
        let got = when_to_take(&facts);
        let ok = if want["take"].as_bool().unwrap() { got == When::Take } else { got == When::Wait(want["wait"].as_f64()) };
        assert!(ok, "when {w}: got {got:?}");
    }
    for t in g["timings"].as_array().unwrap() {
        let got = timing(t["n"].as_u64().unwrap() as usize, t["s"].as_f64(), f(&t["fps"]));
        let want = &t["out"];
        let idx: Vec<usize> = want["indices"].as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect();
        assert_eq!((got.indices, got.fps, got.seconds), (idx, f(&want["fps"]), f(&want["seconds"])), "timing {t}");
    }
    for t in g["thins"].as_array().unwrap() {
        let kept: Vec<Kept> = t["list"].as_array().unwrap().iter().map(|k| Kept { id: k["id"].as_str().unwrap().into(), at: f(&k["at"]), bytes: k["bytes"].as_u64().unwrap() }).collect();
        let lim = Limits { pictures: t["limits"]["pictures"].as_u64().unwrap() as usize, bytes: t["limits"]["bytes"].as_f64().unwrap() as u64 };
        assert_eq!(over_bound(&kept, &lim), t["over"].as_bool().unwrap());
        let (drop, gap) = thin(&kept, &lim, f(&t["gap"]));
        let want: Vec<String> = t["out"]["drop"].as_array().unwrap().iter().map(|d| d.as_str().unwrap().into()).collect();
        assert_eq!((drop, gap), (want, f(&t["out"]["gapMs"])), "thin {t}");
        let sorted: Vec<String> = in_order(&kept).into_iter().map(|k| k.id).collect();
        assert_eq!(sorted, t["sorted"].as_array().unwrap().iter().map(|d| d.as_str().unwrap().to_string()).collect::<Vec<_>>());
    }
    for h in g["hashes"].as_array().unwrap() {
        let px: Vec<u8> = h["pixels"].as_array().unwrap().iter().map(|p| p.as_u64().unwrap() as u8).collect();
        assert_eq!(pixel_hash(&px) as u64, h["hash"].as_u64().unwrap(), "hash {h}");
    }
    for s in g["sessions"].as_array().unwrap() {
        assert_eq!(session_name(f(&s["t"])), s["name"].as_str().unwrap());
    }
    for i in g["ids"].as_array().unwrap() {
        let id = picture_id(i["s"].as_str().unwrap(), i["n"].as_u64().unwrap());
        assert_eq!(id, i["id"].as_str().unwrap());
        let p = parse_picture_id(&id).unwrap();
        assert_eq!((p.0.as_str(), p.1), (i["parsed"]["session"].as_str().unwrap(), i["parsed"]["n"].as_u64().unwrap()));
    }
    for b in g["badIds"].as_array().unwrap() {
        assert!(parse_picture_id(b["id"].as_str().unwrap()).is_none() == b["parsed"].is_null(), "bad id {b}");
    }
    let entries: Vec<Entry> = g["latest"]["entries"].as_array().unwrap().iter().map(|e| Entry { id: e["id"].as_str().unwrap().into(), size: e["size"].as_u64().unwrap(), modified: f(&e["modified"]) }).collect();
    let l = latest_session(&entries).unwrap();
    let want = &g["latest"]["out"];
    assert_eq!(l.session, want["session"].as_str().unwrap());
    assert_eq!(l.pictures.iter().map(|k| k.id.clone()).collect::<Vec<_>>(), want["pictures"].as_array().unwrap().iter().map(|k| k["id"].as_str().unwrap().to_string()).collect::<Vec<_>>());
    assert_eq!(l.others, want["others"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect::<Vec<_>>());
    assert!(latest_session(&[]).is_none() && g["latest"]["none"].is_null());
    let day = 86_400_000.0;
    let stale = stale_ids(&[Entry { id: entries[0].id.clone(), size: 0, modified: 0.0 }, Entry { id: entries[1].id.clone(), size: 0, modified: 20.0 * day }, Entry { id: "nope".into(), size: 0, modified: 0.0 }], 21.0 * day);
    assert_eq!(stale, g["stale"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect::<Vec<_>>());
    for s in g["speed"].as_array().unwrap() {
        assert_eq!(speed_up(f(&s["a"]), f(&s["b"])), f(&s["out"]));
    }
    for w in g["words"].as_array().unwrap() {
        assert_eq!(words(f(&w["s"])), w["out"].as_str().unwrap(), "words {w}");
    }
    for w in g["clocks"].as_array().unwrap() {
        assert_eq!(clock(f(&w["s"])), w["out"].as_str().unwrap(), "clock {w}");
    }
    for s in g["sizes"].as_array().unwrap() {
        let kind = match s["f"].as_str().unwrap() {
            "gif" => Kind::Gif,
            "webm" => Kind::Webm,
            _ => Kind::Mp4,
        };
        let got = export_size(s["w"].as_u64().unwrap() as u32, s["h"].as_u64().unwrap() as u32, kind);
        assert_eq!((got.0 as u64, got.1 as u64), (s["out"]["width"].as_u64().unwrap(), s["out"]["height"].as_u64().unwrap()), "size {s}");
    }
    assert_eq!((fps_for(Kind::Mp4), fps_for(Kind::Webm), fps_for(Kind::Gif)), (f(&g["fps"]["mp4"]), f(&g["fps"]["webm"]), f(&g["fps"]["gif"])));
}

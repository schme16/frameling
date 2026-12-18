//! Round trips: JSON read into the types and written back with the JS-style writer is the same JSON value.

use super::*;
use crate::json;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

/// Reads `text` into `T`, writes it back and checks the value is unchanged. Returns the parsed value for more checks.
fn round_trip<T: Serialize + DeserializeOwned>(text: &str) -> T {
    let original: Value = serde_json::from_str(text).expect("the test JSON is valid");
    let parsed: T = serde_json::from_str(text).unwrap_or_else(|e| panic!("did not parse: {e}"));
    let back = json::to_vec(&parsed).unwrap();
    let again: Value = serde_json::from_slice(&back).unwrap();
    assert_eq!(again, original, "round trip changed the value: {}", String::from_utf8_lossy(&back));
    parsed
}

const BASE_LAYER: &str = r#""visible":true,"locked":false,"opacity":1"#;

#[test]
fn each_layer_kind() {
    let text = format!(
        r#"[
        {{"id":"l1","kind":"vector","name":"Ink",{BASE_LAYER},"cels":[],"drawMode":"merge","rig":{{"bones":[]}},"future":{{"deep":[1,2,{{"x":null}}]}}}},
        {{"id":"l2","kind":"pixel","name":"Paint",{BASE_LAYER},"cels":[],"pixelSize":2,"paletteLock":true,"slices":[{{"id":"s","name":"a","x":0,"y":1,"w":2,"h":3,"center":{{"x":1,"y":1,"w":1,"h":1}},"pivot":{{"x":0,"y":0}},"keys":[{{"frame":0,"x":0,"y":1,"w":2,"h":3,"extra":1}}]}}]}},
        {{"id":"l3","kind":"tilemap","name":"Level",{BASE_LAYER},"cels":[],"pixelSize":1}},
        {{"id":"l4","kind":"camera","name":"Cam",{BASE_LAYER},"cels":[],"blend":"normal","mask":"hide","clipToBelow":true,"folder":"f","depth":0.5,"label":"teal","pair":"l1","onion":false,"reference":true,"ext":{{"lipsync":{{"used":true}}}},"newerKey":7}}
    ]"#
    );
    let layers: Vec<Layer> = round_trip(&text);
    assert!(matches!(layers[0], Layer::Vector(_)));
    assert!(matches!(layers[1], Layer::Pixel(_)));
    assert!(matches!(layers[2], Layer::Tilemap(_)));
    match &layers[3] {
        Layer::Camera(c) => assert_eq!(c.rest.get("newerKey"), Some(&serde_json::json!(7))),
        _ => panic!("camera"),
    }
}

#[test]
fn unknown_layer_kind_is_refused() {
    let r = serde_json::from_str::<Layer>(&format!(r#"{{"id":"x","kind":"hologram","name":"n",{BASE_LAYER},"cels":[]}}"#));
    assert!(r.is_err());
}

#[test]
fn unknown_words_and_extra_keys_at_depth() {
    let text = format!(
        r##"{{"id":"l1","kind":"vector","name":"Ink",{BASE_LAYER},"blend":"plaid","label":"mauve","mask":"flip","effects":[{{"id":"e","kind":"swirl","values":{{"a":1,"c":"#fff"}},"keys":[{{"frame":2,"values":{{"a":3}},"z":1}}],"z":2}}],
        "cels":[{{"id":"c","start":0,"length":4,"drawingId":"d","offset":{{"x":1.5,"y":-2,"z":3}},"tween":{{"kind":"morph","ease":"wobble","slice":[0.25,0.75],"spin":1,"facing":0.5,"path":{{"points":[0,1,2,1,1,3,3,4,5,6,7],"orient":true}},"hints":[{{"id":"h","from":{{"x":1,"y":2}},"to":{{"x":3,"y":4}}}}],"more":"yes"}}}},
        {{"id":"c2","start":4,"length":1,"drawingId":"d","tween":{{"ease":[0.1,0.2,0.3,0.4]}}}},
        {{"id":"c3","start":5,"length":1,"drawingId":"d","tween":{{"ease":{{"odd":true}}}}}}]}}"##
    );
    let layer: Layer = round_trip(&text);
    let Layer::Vector(v) = layer else { panic!() };
    assert_eq!(v.base.blend, Some(BlendMode::Other("plaid".into())));
    assert_eq!(v.base.label.as_ref().map(|l| l.as_str()), Some("mauve"));
    let tween = v.base.cels[0].tween.as_ref().unwrap();
    assert_eq!(tween.kind, Some(TweenKind::Other("morph".into())));
    assert_eq!(tween.ease, Easing::Preset(EasePreset::Other("wobble".into())));
    assert!(matches!(v.base.cels[1].tween.as_ref().unwrap().ease, Easing::Bezier(_)));
    assert!(matches!(v.base.cels[2].tween.as_ref().unwrap().ease, Easing::Other(_)));
}

#[test]
fn absent_against_null() {
    // A bone's parent: absent, null and a value are three different files.
    let rig: Rig = round_trip(
        r#"{"bones":[{"id":"a","name":"root","x":0,"y":0,"angle":0,"length":10},{"id":"b","name":"n","parent":null,"x":0,"y":0,"angle":0,"length":10},{"id":"c","name":"k","parent":"a","x":0,"y":0,"angle":0,"length":10,"pin":false}],"poses":[{"id":"p","name":"pose","pose":{"a":{"r":10,"x":1,"y":2,"s":1.5}}}]}"#,
    );
    assert_eq!(rig.bones[0].parent, None);
    assert_eq!(rig.bones[1].parent, Some(None));
    assert_eq!(rig.bones[2].parent, Some(Some("a".into())));
    // Required nullable fields stay null; optional ones stay absent.
    let doc = minimal_doc(r#""background":null"#);
    let parsed: Doc = serde_json::from_str(&doc).unwrap();
    assert_eq!(parsed.background, None);
    assert!(parsed.dpi.is_none() && parsed.tileset.is_none());
    let sel: Vec<SavedSelection> = round_trip(r#"[{"id":"a","name":"n","kind":"shapes","layerId":null,"ids":["s1"]},{"id":"b","name":"n","kind":"pixels","width":2,"height":2,"cover":"AAA="}]"#);
    assert!(matches!(sel[0], SavedSelection::Shapes(_)));
}

#[test]
fn every_shape_kind_with_both_point_forms() {
    let text = r##"{"id":"d1","kind":"vector","ext":{"x":{"y":1}},"shapes":[
        {"id":"s1","type":"stroke","origin":"o","group":"g","repeat":{"kind":"grid","cols":2,"rows":3,"dx":10,"dy":-5},"effects":[{"id":"e","kind":"blur","values":{"radius":2}}],
         "points":[1,2,0.5,3.25,4.5,1],"brush":{"size":8,"thinning":0.5,"smoothing":0.5,"streamline":0.5,"taperStart":0,"taperEnd":0,"capStart":true,"capEnd":false,
         "tip":{"kind":"stamp","shape":"leaf","spacing":1,"jitter":0.2,"angle":"follow","scatter":0,"custom":[[0,0,1,1,2,2]],"seed":4,"turn":0.1,"fixedSize":true,"gapVary":0.3,"nibAngle":3,"fit":"repeat","pieces":{"start":[[1,2]],"inner":[[3,4]]},"count":5,"stiffness":0.5,"body":0,"tone":0.1,"matte":0.2,"paper":"laid","dry":"chalk","streak":0.5,"amount":0.5,"grain":1,"roundness":0.5,"unknownTipKey":1}},
         "realPressure":true,"color":"#112233","opacity":1,"trim":{"start":0,"end":50,"offset":10,"order":"inOrder"}},
        {"id":"s1b","type":"stroke","points":[{"x":1,"y":2,"p":0.5,"tilt":3},{"x":2,"y":3,"p":0.7}],"brush":{"size":8,"thinning":0,"smoothing":0,"streamline":0,"taperStart":0,"taperEnd":0,"capStart":true,"capEnd":true,"tip":{"kind":"spray"}},"color":"#000","opacity":0.5},
        {"id":"s1c","type":"stroke","points":[],"brush":{"size":8,"thinning":0,"smoothing":0,"streamline":0,"taperStart":0,"taperEnd":0,"capStart":true,"capEnd":true},"color":"#000","opacity":0.5},
        {"id":"s2","type":"fill","repeat":{"kind":"ring","count":6,"cx":1,"cy":2,"sweep":180,"turn":false},"paths":[{"points":[0,0,0,1,0,3,1,1,0,0,2,0,1,0,2,3,3,4,5,6,7,8],"closed":true},{"points":[{"x":0,"y":0,"c1":{"x":1,"y":1}},{"x":5,"y":5,"c2":{"x":2,"y":2,"w":1}}],"closed":false}],"color":"#ff0000ff","opacity":1,
         "gradient":{"kind":"diamond","stops":[{"at":0,"color":"#fff"},{"at":1,"color":"#000"}],"from":{"x":0,"y":0},"to":{"x":10,"y":10}}},
        {"id":"s3","type":"path","repeat":{"kind":"mirror","x":1,"y":2,"angle":45,"point":true},"paths":[{"points":[0,0,0],"closed":true}],"fill":null,"stroke":{"color":"#000","width":2,"join":"bevel","cap":"flat","dash":[3,2],"dashOffset":1,"arrowStart":"dot","arrowEnd":"fancy","arrowSize":4,"widths":[{"at":0,"w":1},{"at":1,"w":0.5}],"trim":{"start":0,"end":100,"offset":0}},"opacity":1,
         "fillGradient":{"kind":"radial","stops":[],"from":{"x":0,"y":0},"to":{"x":1,"y":1}},"strokeGradient":{"kind":"swirl","stops":[],"from":{"x":0,"y":0},"to":{"x":1,"y":1}}},
        {"id":"s3b","type":"path","paths":[],"fill":"#fff","stroke":null,"opacity":1},
        {"id":"s4","type":"instance","symbolId":"sym","transform":{"x":1,"y":2,"scaleX":1,"scaleY":1,"rotation":0,"skew":0},"opacity":1,"tint":{"color":"#f00","amount":0.5},"play":"loop","firstFrame":0},
        {"id":"s5","type":"text","text":"hi","font":"Nunito","size":24,"weight":400,"italic":true,"color":"#000","align":"center","lineHeight":1.2,"letterSpacing":0,"opacity":1,"transform":{"x":1,"y":2,"scaleX":1,"scaleY":1,"rotation":0,"skew":0},
         "animators":[{"id":"a","kind":"wave","by":"letter","direction":"out","start":0,"duration":10,"stagger":1,"order":"middle","amount":5,"angle":90,"ease":"easeIn","seed":1,"on":false}],
         "onPath":{"source":"s1","curve":{"points":[0,0,0,3,10,10,20,20],"closed":false},"side":"inside","flip":true,"start":0.1,"offset":2}},
        {"id":"s6","type":"particles","transform":{"x":1,"y":2,"scaleX":1,"scaleY":1,"rotation":0,"skew":0},"emitter":"area","width":1,"height":2,"rate":3,"burst":0,"emitFor":0,"prewarm":true,"life":1,"variance":0.5,"speed":10,"direction":-90,"spread":20,"gravity":0,"wind":0,"drag":0,"wobble":1,
         "sizeStart":1,"sizeEnd":2,"colorStart":"#fff","colorEnd":"#000","colorBy":"random","opacityStart":1,"opacityEnd":0,"spin":0,"sprite":"symbol","symbolId":"sym","seed":1,"max":100,"opacity":1,"preset":"snow"}
    ],"pose":{"a":{"r":5}}}"##;
    let d: Drawing = round_trip(text);
    let Drawing::Vector(v) = d else { panic!() };
    assert_eq!(v.shapes.len(), 9);
    let Shape::Stroke(s) = &v.shapes[0] else { panic!() };
    assert!(matches!(s.points, Points::Packed(_)));
    let Shape::Stroke(s) = &v.shapes[1] else { panic!() };
    assert!(matches!(s.points, Points::Objects(_)));
}

#[test]
fn unknown_shapes_are_kept_in_place() {
    let text = r##"{"id":"d","kind":"vector","shapes":[
        {"id":"u0","type":"hologram","depth":3},
        {"id":"s1","type":"fill","paths":[],"color":"#fff","opacity":1},
        {"id":"u1","type":"sparkle"},
        {"id":"u2","type":"sparkle2"},
        {"id":"s2","type":"fill","paths":[],"color":"#fff","opacity":1},
        {"id":"u3","type":42}
    ]}"##;
    let d: Drawing = round_trip(text);
    let Drawing::Vector(v) = d else { panic!() };
    assert_eq!(v.shapes.len(), 2);
    let at: Vec<f64> = v.kept.iter().map(|k| k.at).collect();
    assert_eq!(at, vec![0.0, 1.0, 1.0, 2.0]);
    // A known type that is malformed is an error, not a silently kept shape.
    assert!(serde_json::from_str::<Drawing>(r#"{"id":"d","kind":"vector","shapes":[{"id":"s","type":"fill"}]}"#).is_err());
}

#[test]
fn other_drawing_kinds() {
    let d: Drawing = round_trip(r#"{"id":"p","kind":"pixel","x":2,"y":3,"width":4,"height":4,"pixels":"pixels/p.png","ext":{"a":1},"more":[1]}"#);
    assert!(matches!(d, Drawing::Pixel(_)));
    round_trip::<Drawing>(r#"{"id":"p","kind":"pixel","width":0,"height":0,"pixels":""}"#);
    round_trip::<Drawing>(r#"{"id":"t","kind":"tilemap","columns":2,"rows":2,"cells":[0,1,2147483649,268435457]}"#);
    round_trip::<Drawing>(r#"{"id":"c","kind":"camera","view":{"x":100,"y":50,"zoom":1.5,"rotation":-3,"fit":{"k":0.5,"w":10,"h":20}}}"#);
    assert!(serde_json::from_str::<Drawing>(r#"{"id":"c","kind":"hologram"}"#).is_err());
}

#[test]
fn symbols_tiles_flow_and_the_rest_of_the_document() {
    let text = format!(
        r##"{{"format":"frameling","version":5,"id":"doc","name":"All","lineage":true,"width":64,"height":48,"fps":12,"dpi":300,"length":24,"animated":true,"background":"#ffffff",
        "layers":[{{"id":"l1","kind":"vector","name":"Ink",{BASE_LAYER},"cels":[{{"id":"c","start":0,"length":24,"drawingId":"d1"}}]}}],
        "drawings":{{"d1":{{"id":"d1","kind":"vector","shapes":[]}}}},
        "clips":[{{"id":"k","name":"idle","start":0,"end":3,"loop":false,"direction":"pingpong-reverse","repeat":3}},{{"id":"k2","name":"run","start":4,"end":7,"loop":true,"direction":"sideways"}}],
        "markers":[{{"id":"m","name":"hit","frame":2}}],"swatches":[{{"id":"w","name":"red","color":"#f00"}}],
        "tileset":{{"tileWidth":16,"tileHeight":16,"gridX":1,"gridY":2,"tiles":[{{"key":1,"name":"grass","frames":[{{"drawingId":"t1","duration":1}}],
            "collision":{{"shapes":[{{"kind":"box","x":0,"y":0,"w":16,"h":16}},{{"kind":"polygon","points":[{{"x":0,"y":0}},{{"x":16,"y":0}},{{"x":0,"y":16}}]}}],"oneWay":true}},
            "data":{{"solid":true,"damage":2.5,"label":"hi"}},"terrain":{{"id":1,"bits":{{"right":1,"top-left":2}}}}}}],"nextKey":2,"dataLayers":[{{"name":"solid","type":"bool"}}],"terrains":[{{"id":1,"name":"grass","color":"#0f0"}}],"terrainMode":"sides","nextTerrain":2}},
        "palette":{{"name":"Pal","colors":["#000000","#ffffff"],"ramps":[0],"names":["a","b"],"rampNames":{{"0":"Greys"}}}},
        "folders":{{"f":{{"id":"f","name":"Group","visible":true,"opacity":0.5,"blend":"multiply","effects":[],"parent":"g"}}}},
        "symbols":{{"sym":{{"id":"sym","name":"Hand","layers":[],"length":4,"origin":{{"x":1,"y":2}},"frameLabels":["A","E"]}}}},
        "flow":{{"start":"k","transitions":[{{"id":"t","from":"*","to":"k","when":"now","trigger":"jump","conditions":[{{"input":"speed","op":">=","value":0.5}},{{"input":"grounded","op":"==","value":true}}],"blend":0.25}}],"positions":{{"k":{{"x":1,"y":2}}}},"inputs":[{{"name":"speed","kind":"number","start":0}},{{"name":"grounded","kind":"toggle","start":true}}],"anyFirst":false}},
        "audio":[{{"id":"a","name":"boom","start":-3,"volume":0.5,"muted":true,"data":"audio/a.wav","mime":"audio/wav","duration":1.5}}],
        "pictures":[{{"id":"p","name":"model.png","data":"pictures/p.png","mime":"image/png","width":10,"height":20}}],
        "guides":[{{"id":"g","axis":"x","at":10}}],
        "notes":[{{"id":"n","x":1,"y":2,"text":"hi","pin":"frame","frame":3,"layer":"l1","board":"b","by":"me","at":1700000000000,"done":true,"replies":[{{"id":"r","text":"ok","by":"you","at":1}}]}}],
        "marks":[{{"id":"mk","kind":"arrow","pts":[1,2,3,4],"color":"#f00","w":3,"text":"x","pin":"layer","frame":1,"layer":"l1","board":"b","by":"me","at":2}}],
        "inOut":{{"start":1,"end":5}},"perspective":{{"points":[{{"x":1,"y":2}}]}},
        "artboards":[{{"id":"b1","name":"Main","x":0,"y":0,"exportName":"main"}},
          {{"id":"b2","name":"Alt","x":100,"y":0,"content":{{"width":10,"height":10,"background":null,"length":1,"fps":8,"layers":[],"cels":{{"l1":[{{"id":"c","start":0,"length":1,"drawingId":"d1"}}]}},"clips":[],"markers":[],"flow":{{"transitions":[]}},"audio":[],"guides":[],"inOut":{{"start":0,"end":0}},"perspective":{{"points":[]}}}}}},
          {{"id":"b3","name":"Var","x":0,"y":100,"variationOf":"b1","framing":{{"mode":"bars","sig":"abc"}},"overrides":{{
             "stage":{{"set":{{"width":20,"background":null}},"del":["flow"]}},
             "layers":{{"items":{{"l1":{{"patch":{{"set":{{"visible":false}}}},"sub":{{"items":{{"c":{{"patch":{{"set":{{"length":2}}}}}}}},"removed":["c9"],"order":["c"]}}}}}},"removed":["l9"],"added":[{{"id":"l7","kind":"camera","name":"cam",{BASE_LAYER},"cels":[]}}],"order":["l7","l1"]}},
             "drawings":{{"d1":{{"replaced":true,"patch":{{"del":["pose"]}},"shapes":{{"items":{{"s":{{"patch":{{"set":{{"color":"#0f0"}}}}}}}},"added":[{{"id":"n1","type":"fill","paths":[{{"points":[{{"x":0,"y":0}}],"closed":true}}],"color":"#fff","opacity":1}}]}},"view":{{"set":{{"zoom":2}}}},
                 "diff":{{"rect":{{"x":1,"y":1,"w":2,"h":2,"pixels":"pixels/diff_a.png"}},"rects":[{{"x":1,"y":1,"w":2,"h":2,"pixels":"pixels/diff_b.png"}}],"cells":[1,5,2,6]}}}}}},
             "audio":{{"items":{{"a":{{"patch":{{"set":{{"volume":0}}}}}}}},"removed":[],"added":[{{"id":"a2","name":"n","start":0,"data":"audio/a2.wav","mime":"audio/wav"}}]}},
             "palette":{{"changes":[{{"from":"#000000","to":"#111111"}}]}}}}}},
          {{"id":"b4","name":"Old var","x":0,"y":200,"variationOf":"b1","overrides":{{"palette":{{"name":"Whole","colors":["#000000"]}}}}}}],
        "activeArtboard":"b1","sharedLayers":true,"sprite":{{"way":"hologram"}},"tileOverwrite":"keep","tileSlots":{{"b1":{{"2":{{"board":"b2","flipX":true}},"7":{{"flipY":true,"future":1}}}}}},"ext":{{"lipsync":{{"used":true}}}},
        "exports":{{"last":{{"settings":{{"format":"gif","loop":true,"scale":2,"nested":{{"a":null}}}},"way":"w"}},"ways":[{{"id":"w","name":"Web","settings":{{"format":"webm"}}}}]}},
        "history":{{"v":1,"undo":10,"redo":0,"dropped":3}},"variationOpen":"b3","editing":[{{"symbolId":"sym","instanceId":"i","layers":[],"length":4,"frame":0,"activeLayerId":null,"matrix":[1,0,0,1,0,0]}}],
        "selections":[],"newerThing":{{"deep":{{"er":[1,2,3]}}}}}}"##
    );
    let d: Doc = round_trip(&text);
    assert_eq!(d.sprite.as_ref().unwrap().way, SpriteWay::Other("hologram".into()));
    assert_eq!(d.tile_overwrite, Some(TileOverwrite::Keep));
    let slot = &d.tile_slots.as_ref().unwrap()["b1"]["2"];
    assert_eq!((slot.board.as_deref(), slot.flip_x, slot.flip_y), (Some("b2"), Some(true), None));
    assert!(d.tile_slots.as_ref().unwrap()["b1"]["7"].rest.contains_key("future"));
    assert_eq!(d.clips[0].direction, Some(ClipDirection::PingpongReverse));
    assert!(d.rest.contains_key("newerThing"));
    let pal = d.artboards.as_ref().unwrap()[3].overrides.as_ref().unwrap().palette.as_ref().unwrap();
    assert!(pal.changes.is_none() && pal.rest.contains_key("colors"));
}

fn minimal_doc(extra: &str) -> String {
    format!(r#"{{"format":"frameling","version":3,"id":"d","name":"n","width":10,"height":10,"fps":12,"length":1,{extra},"layers":[],"drawings":{{}},"clips":[],"markers":[],"swatches":[]}}"#)
}

#[test]
fn minimal_document_and_manifest() {
    round_trip::<Doc>(&minimal_doc(r##""background":"#fff""##));
    round_trip::<Doc>(&minimal_doc(r#""background":null"#));
    round_trip::<Manifest>(r#"{"format":"frameling","version":5,"app":"0.1.0","created":"2026-11-29T00:00:00.000Z","name":"n"}"#);
}

#[test]
fn the_trim_choice_in_saved_export_settings_is_kept_and_older_settings_read_without_it() {
    let v: serde_json::Value = serde_json::from_str(r#"{"last":{"settings":{"format":"gif","trim":true}},"ways":[{"id":"w","name":"Old","settings":{"format":"png","scale":2}}]}"#).unwrap();
    let got = crate::load::read::read_exports(Some(&v)).unwrap();
    assert_eq!(got["last"]["settings"]["trim"], true);
    assert!(got["ways"][0]["settings"].get("trim").is_none(), "an older way has no trim, which means off");
}

#[test]
fn constants() {
    assert_eq!(NEWEST_FORMAT_VERSION, PACKED_POINTS_FORMAT_VERSION);
    assert_eq!(LAYER_LABELS.len(), 8);
    assert_eq!(TILE_KEY_MASK & (TILE_FLIP_X | TILE_FLIP_Y | TILE_FLIP_D), 0);
}

/// The fixture the TypeScript tests use, read from its zip and round-tripped when it is in the repo.
#[test]
fn real_fixture_round_trips() {
    use std::io::Read;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pan-fill-gap.frameling");
    let Ok(file) = std::fs::File::open(&path) else {
        eprintln!("fixture not found, skipping");
        return;
    };
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let mut text = String::new();
    zip.by_name("doc.json").unwrap().read_to_string(&mut text).unwrap();
    let doc: Doc = round_trip(&text);
    assert!(!doc.drawings.is_empty());
    let mut manifest = String::new();
    zip.by_name("manifest.json").unwrap().read_to_string(&mut manifest).unwrap();
    round_trip::<Manifest>(&manifest);
}

/// Every golden file the Rust reader is checked against: the ones a good Frameling wrote round-trip exactly. The
/// `damaged-` and `refuse-` ones are for the loader's repairs, so a strict parse may refuse them.
#[test]
fn golden_files_round_trip() {
    use std::io::Read;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/file");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        eprintln!("goldens not found, skipping");
        return;
    };
    let mut failed = Vec::new();
    let mut checked = 0;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.ends_with(".frameling") || name.starts_with("damaged-") || name.starts_with("refuse-") {
            continue;
        }
        let Ok(mut zip) = zip::ZipArchive::new(std::fs::File::open(e.path()).unwrap()) else { continue };
        let Ok(mut entry) = zip.by_name("doc.json") else { continue };
        let mut text = String::new();
        entry.read_to_string(&mut text).unwrap();
        checked += 1;
        let original: Value = serde_json::from_str(&text).unwrap();
        match serde_json::from_str::<Doc>(&text) {
            Err(err) => failed.push(format!("{name}: {err}")),
            Ok(doc) => {
                let back: Value = serde_json::from_slice(&json::to_vec(&doc).unwrap()).unwrap();
                if back != original {
                    failed.push(format!("{name}: round trip changed the value"));
                }
            }
        }
    }
    assert!(failed.is_empty(), "{} of {checked} golden files failed:\n{}", failed.len(), failed.join("\n"));
}

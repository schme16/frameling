//! The code, the link, the handshake secret and the handshake itself, held to today's (`test/native/share.gen.test.ts` writes
//! `native/goldens/share/`, and `rfc9382.json` is the RFC's own Appendix B).

use fl_share::code::{Why, format_code, masked_code, parse_code};
use fl_share::derive::{secret_to_w, topic_for};
use fl_share::link::{LinkVerdict, code_from_args, code_from_link, code_from_paste, link_verdict, looks_like_link, text_to_copy};
use fl_share::spake2::{Options, Role, Spake2};
use serde_json::Value;
use std::path::PathBuf;

fn read(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/share").join(name);
    serde_json::from_str(&std::fs::read_to_string(p).expect("the goldens exist (see the generator)")).unwrap()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn codes_read_the_way_today_s_do() {
    let g = read("code.json");
    assert_eq!(g["count"], fl_share::code::words().len());
    for c in g["cases"].as_array().unwrap() {
        let text = c["text"].as_str().unwrap();
        let want = &c["result"];
        match parse_code(text) {
            Ok(code) => {
                assert_eq!(want["ok"], true, "{text:?}");
                assert_eq!(want["code"], format_code(&code).as_str(), "{text:?}");
                assert_eq!(want["masked"], masked_code(&code).as_str());
            }
            Err(why) => {
                assert_eq!(want["ok"], false, "{text:?}");
                let name = match &why {
                    Why::Empty => "empty",
                    Why::Short => "short",
                    Why::Long => "long",
                    Why::Unknown(_) => "unknown",
                };
                assert_eq!(want["why"], name, "{text:?}");
                if let Why::Unknown(w) = &why {
                    assert_eq!(want["word"], w.as_str());
                }
            }
        }
    }
}

#[test]
fn links_read_the_way_today_s_do() {
    let g = read("link.json");
    for c in g["cases"].as_array().unwrap() {
        let l = c["link"].as_str().unwrap();
        assert_eq!(c["code"].as_str(), code_from_link(l).as_deref(), "{l:?}");
        assert_eq!(c["looks"], looks_like_link(l), "{l:?}");
        assert_eq!(c["paste"].as_str().unwrap(), code_from_paste(l), "{l:?}");
    }
    for a in g["args"].as_array().unwrap() {
        let args: Vec<String> = a["args"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
        assert_eq!(a["code"].as_str(), code_from_args(&args).as_deref());
    }
    for c in g["copies"].as_array().unwrap() {
        let code = c["code"].as_str().unwrap();
        assert_eq!(c["link"].as_str().unwrap(), text_to_copy(code, false));
        assert_eq!(c["message"].as_str().unwrap(), text_to_copy(code, true));
    }
    for v in g["verdicts"].as_array().unwrap() {
        let got = link_verdict(v["code"].as_str().unwrap(), v["mine"].as_str().unwrap(), v["asking"].as_bool().unwrap());
        let want = match v["v"].as_str().unwrap() {
            "ask" => LinkVerdict::Ask,
            "yours" => LinkVerdict::Yours,
            _ => LinkVerdict::Busy,
        };
        assert_eq!(got, want);
    }
}

#[test]
fn the_meeting_place_and_the_password_number_are_today_s() {
    for c in read("derive.json")["cases"].as_array().unwrap() {
        let list = |k: &str| c[k].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_string()).collect::<Vec<_>>();
        let code = fl_share::code::ShareCode { meet: list("meet"), secret: list("secret") };
        assert_eq!(c["topic"].as_str().unwrap(), hex(&topic_for(&code.meet)));
        assert_eq!(c["w"].as_str().unwrap(), hex(&secret_to_w(&code)));
    }
}

#[test]
fn the_handshake_reproduces_every_value_in_the_rfc_vectors() {
    for (i, v) in read("rfc9382.json").as_array().unwrap().iter().enumerate() {
        let s = |k: &str| unhex(v[k].as_str().unwrap());
        let arr = |k: &str| -> [u8; 32] { s(k).try_into().unwrap() };
        let (id_a, id_b) = (v["A"].as_str().unwrap().as_bytes(), v["B"].as_str().unwrap().as_bytes());
        let a = Spake2::new(Options { role: Role::A, w: arr("w"), id_a, id_b, aad: b"", x: Some(arr("x")) }).unwrap();
        let b = Spake2::new(Options { role: Role::B, w: arr("w"), id_a, id_b, aad: b"", x: Some(arr("y")) }).unwrap();
        assert_eq!(a.message.to_vec(), s("pA"), "vector {i}");
        assert_eq!(b.message.to_vec(), s("pB"), "vector {i}");
        let (ma, mb) = (a.message, b.message);
        let ra = a.finish(&mb).unwrap();
        let rb = b.finish(&ma).unwrap();
        for r in [&ra, &rb] {
            assert_eq!(r.parts.k, s("K"));
            assert_eq!(r.parts.tt, s("TT"));
            assert_eq!(r.key.to_vec(), s("Ke"));
            assert_eq!(r.parts.ka.to_vec(), s("Ka"));
            assert_eq!(r.parts.kc_a.to_vec(), s("KcA"));
            assert_eq!(r.parts.kc_b.to_vec(), s("KcB"));
            assert_eq!(r.parts.confirm_a.to_vec(), s("confA"));
            assert_eq!(r.parts.confirm_b.to_vec(), s("confB"));
        }
        assert!(ra.verify(&s("confB")) && rb.verify(&s("confA")));
        assert!(!ra.verify(&s("confA")));
    }
}

#[test]
fn different_passwords_or_channels_never_agree_and_bad_points_are_refused() {
    let (id_a, id_b) = (b"r".as_slice(), b"s".as_slice());
    let mut w1 = [0u8; 32];
    w1[31] = 7;
    let mut w2 = [0u8; 32];
    w2[31] = 8;
    let run = |wa: [u8; 32], wb: [u8; 32], aad_a: &[u8], aad_b: &[u8]| {
        let a = Spake2::new(Options { role: Role::A, w: wa, id_a, id_b, aad: aad_a, x: None }).unwrap();
        let b = Spake2::new(Options { role: Role::B, w: wb, id_a, id_b, aad: aad_b, x: None }).unwrap();
        let (ma, mb) = (a.message, b.message);
        (a.finish(&mb).unwrap(), b.finish(&ma).unwrap())
    };
    let (ra, rb) = run(w1, w1, b"x", b"x");
    assert_eq!(ra.key, rb.key);
    assert!(ra.verify(&rb.confirm) && rb.verify(&ra.confirm));
    let (ra, rb) = run(w1, w2, b"x", b"x");
    assert!(!ra.verify(&rb.confirm) && !rb.verify(&ra.confirm));
    let (ra, rb) = run(w1, w1, b"x", b"y");
    assert!(!ra.verify(&rb.confirm), "a different channel binding is a different run");
    let a = Spake2::new(Options { role: Role::A, w: w1, id_a, id_b, aad: b"", x: None }).unwrap();
    assert!(a.finish(&[4u8; 65]).is_none(), "not on the curve");
    let a = Spake2::new(Options { role: Role::A, w: w1, id_a, id_b, aad: b"", x: None }).unwrap();
    assert!(a.finish(&[0u8; 10]).is_none(), "wrong length");
}

//! Writes the scenes as JSON for the Chromium reference page.
fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "out/scenes".into());
    std::fs::create_dir_all(&dir).unwrap();
    for sc in bk_common::gen::quality_scenes() {
        std::fs::write(format!("{dir}/{}.json", sc.name), serde_json::to_string(&sc).unwrap()).unwrap();
    }
    let n = std::env::var("BK_STROKES").ok().and_then(|v| v.parse().ok()).unwrap_or(5000);
    let sc = bk_common::gen::stress(n);
    std::fs::write(format!("{dir}/stress.json"), serde_json::to_string(&sc).unwrap()).unwrap();
    let ex = bk_common::gen::stress_extra();
    std::fs::write(format!("{dir}/stress-extra.json"), serde_json::to_string(&ex).unwrap()).unwrap();
}

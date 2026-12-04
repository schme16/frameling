use super::*;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::Arc;

fn v(t: &str) -> Version {
    Version::parse(t).unwrap_or_else(|| panic!("{t} should be a version"))
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fl-update-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn versions_compare_the_way_semver_does() {
    assert!(v("0.2.0") > v("0.1.9"));
    assert!(v("v1.0.0") > v("1.0.0-beta.3"));
    assert!(v("1.0.0-beta.10") > v("1.0.0-beta.9"));
    assert!(v("1.0.0-beta") < v("1.0.0-beta.1"));
    assert_eq!(v("1.2.3+abc"), v("1.2.3"));
    assert_eq!(v("v1.2.3").text(), "1.2.3");
    for bad in ["", "1", "1.2", "1.2.3.4", "a.b.c", "1.2.3-", "1.2.3-a b", "../1.2.3", "1.2.3/x"] {
        assert!(Version::parse(bad).is_none(), "{bad:?} is not a version");
    }
}

#[test]
fn the_version_comes_from_the_file_name_not_the_tag() {
    let k = Kind::AppImage;
    assert_eq!(version_in_name("frameling-0.3.1-linux-x86_64.AppImage", k).unwrap().text(), "0.3.1");
    assert_eq!(version_in_name("frameling-1.0.0-beta.2-linux-x86_64.AppImage", k).unwrap().text(), "1.0.0-beta.2");
    // Another platform's file, the Electron build, and the checksums are not this machine's build.
    assert!(version_in_name("frameling-0.3.1-windows-x86_64.zip", k).is_none());
    assert!(version_in_name("Frameling-0.0.1-linux-x64.AppImage", k).is_none());
    assert!(version_in_name("frameling-0.3.1-SHA256SUMS.txt", k).is_none());
    assert!(version_in_name("frameling--linux-x86_64.AppImage", k).is_none());
    // The names the updater looks for are the ones the workflow writes.
    assert_eq!(Kind::Tarball.file_name("0.3.1"), "frameling-0.3.1-linux-x86_64.tar.gz");
    assert_eq!(Kind::MacZip.file_name("0.3.1"), "frameling-0.3.1-macos-universal.zip");
    assert_eq!(sums_name("0.3.1"), "frameling-0.3.1-SHA256SUMS.txt");
}

#[test]
fn the_kind_follows_the_machine() {
    assert_eq!(Kind::detect("linux", "x86_64", true), Some(Kind::AppImage));
    assert_eq!(Kind::detect("linux", "x86_64", false), Some(Kind::Tarball));
    assert_eq!(Kind::detect("windows", "x86_64", false), Some(Kind::WindowsZip));
    assert_eq!(Kind::detect("macos", "aarch64", false), Some(Kind::MacZip));
    assert_eq!(Kind::detect("linux", "aarch64", false), None);
}

#[test]
fn the_mac_bundle_is_found_from_the_program() {
    assert_eq!(mac_bundle(Path::new("/Applications/Frameling.app/Contents/MacOS/frameling")), Some(PathBuf::from("/Applications/Frameling.app")));
    assert_eq!(mac_bundle(Path::new("/usr/bin/frameling")), None);
}

#[test]
fn checksums_are_read_the_way_sha256sum_writes_them() {
    let h = "a".repeat(64);
    let text = format!("{h}  frameling-0.2.0-linux-x86_64.AppImage\n{} *other\nnot a line\n", "B".repeat(64));
    assert_eq!(parse_sums(&text, "frameling-0.2.0-linux-x86_64.AppImage"), Some(h));
    assert_eq!(parse_sums(&text, "other"), Some("b".repeat(64)));
    assert_eq!(parse_sums(&text, "missing"), None);
    assert_eq!(parse_sums("abc  file", "file"), None, "a short hash is not a checksum");
}

#[test]
fn notes_lose_their_marks_and_are_cut_short() {
    let body = "## What's new\n\n- **Faster** brushes, see [the page](https://x.y/z)\n- ![shot](a.png)Clean lines\n\n---\n```\ncode\n```\nplain words\n";
    let (lines, more) = notes_lines(body, 12);
    assert_eq!(lines, vec![(true, "What's new".to_string()), (false, "Faster brushes, see the page".to_string()), (false, "Clean lines".to_string()), (false, "plain words".to_string())]);
    assert!(!more);
    let (lines, more) = notes_lines("a\nb\nc\nd", 2);
    assert_eq!(lines.len(), 2);
    assert!(more);
}

// ---- choosing a release

fn asset(name: &str, size: u64) -> ApiAsset {
    ApiAsset { name: name.to_string(), size, browser_download_url: format!("https://github.com/x/y/releases/download/t/{name}") }
}

fn rel(tag: &str, draft: bool, pre: bool, version: &str, kinds: &[Kind]) -> ApiRelease {
    let mut assets: Vec<ApiAsset> = kinds.iter().map(|k| asset(&k.file_name(version), 1000)).collect();
    assets.push(asset(&sums_name(version), 100));
    assets.push(asset("Frameling-0.0.1-linux-x64.AppImage", 5000));
    ApiRelease { html_url: format!("https://github.com/x/y/releases/tag/{tag}"), body: Some("- new things".into()), draft, prerelease: pre, assets }
}

fn env_for(dir: &Path, kind: Kind, current: &str) -> Env {
    let path = dir.join("frameling");
    fs::write(&path, b"old").unwrap();
    Env { url: String::new(), current: v(current), target: Some(Target { kind, path: path.clone(), restart: path }), allow_http: false }
}

#[test]
fn the_newest_published_native_release_is_offered() {
    let dir = temp("decide");
    let env = env_for(&dir, Kind::AppImage, "0.1.0");
    let list = vec![
        rel("build-1", false, false, "0.1.0", &[Kind::AppImage]),
        rel("build-3", true, false, "0.9.0", &[Kind::AppImage]),
        rel("build-2", false, false, "0.3.0", &[Kind::AppImage, Kind::Tarball]),
        rel("build-0", false, true, "0.8.0", &[Kind::AppImage]),
        // An Electron-only release: nothing native on it.
        ApiRelease { html_url: String::new(), body: None, draft: false, prerelease: false, assets: vec![asset("Frameling-0.0.9-linux-x64.AppImage", 10)] },
    ];
    let Verdict::Offer(r) = decide(&env, list, "", "", false) else { panic!("an offer") };
    assert_eq!(r.version.text(), "0.3.0", "not the draft, not the pre-release, not the old one");
    let plan = r.plan.expect("a plan");
    assert_eq!(plan.asset.name, "frameling-0.3.0-linux-x86_64.AppImage");
    assert_eq!(plan.sums.name, "frameling-0.3.0-SHA256SUMS.txt");
    assert_eq!(r.page, "https://github.com/x/y/releases/tag/build-2");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn nothing_newer_is_the_newest() {
    let dir = temp("newest");
    let env = env_for(&dir, Kind::AppImage, "0.3.0");
    assert!(matches!(decide(&env, vec![rel("a", false, false, "0.3.0", &[Kind::AppImage])], "", "", false), Verdict::Newest));
    assert!(matches!(decide(&env, vec![], "", "", false), Verdict::Newest));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn skipping_and_putting_off_are_remembered_but_asking_by_hand_ignores_them() {
    let dir = temp("skip");
    let env = env_for(&dir, Kind::AppImage, "0.1.0");
    let list = || vec![rel("a", false, false, "0.2.0", &[Kind::AppImage])];
    assert!(matches!(decide(&env, list(), "0.2.0", "", false), Verdict::Skipped(_)));
    assert!(matches!(decide(&env, list(), "v0.2.0", "", false), Verdict::Skipped(_)), "two spellings of one version");
    assert!(matches!(decide(&env, list(), "", "0.2.0", false), Verdict::Later(_)));
    assert!(matches!(decide(&env, list(), "0.2.0", "0.2.0", true), Verdict::Offer(_)));
    // A newer one than the skipped one is still offered.
    assert!(matches!(decide(&env, list(), "0.1.5", "", false), Verdict::Offer(_)));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn without_the_checksums_it_only_points_at_the_page() {
    let dir = temp("nosums");
    let env = env_for(&dir, Kind::AppImage, "0.1.0");
    let mut r = rel("a", false, false, "0.2.0", &[Kind::AppImage]);
    r.assets.retain(|a| !a.name.ends_with("SHA256SUMS.txt"));
    let Verdict::Offer(r) = decide(&env, vec![r], "", "", false) else { panic!("an offer") };
    assert!(r.plan.is_none());
    assert!(!r.why.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_download_address_that_is_not_https_is_not_followed() {
    let dir = temp("http");
    let env = env_for(&dir, Kind::AppImage, "0.1.0");
    let mut r = rel("a", false, false, "0.2.0", &[Kind::AppImage]);
    r.assets[0].browser_download_url = "http://evil.example/x".into();
    let Verdict::Offer(r) = decide(&env, vec![r], "", "", false) else { panic!("an offer") };
    assert!(r.plan.is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_machine_with_no_build_still_hears_about_the_release() {
    let env = Env { url: String::new(), current: v("0.1.0"), target: None, allow_http: false };
    let Verdict::Offer(r) = decide(&env, vec![rel("a", false, false, "0.2.0", &[Kind::AppImage])], "", "", false) else { panic!("an offer") };
    assert!(r.plan.is_none());
}

// ---- putting a build in

fn tar_gz(path: &Path, files: &[(&str, &[u8])]) {
    let gz = flate2::write::GzEncoder::new(File::create(path).unwrap(), flate2::Compression::fast());
    let mut b = tar::Builder::new(gz);
    for (name, data) in files {
        let mut h = tar::Header::new_gnu();
        h.set_size(data.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        b.append_data(&mut h, name, *data).unwrap();
    }
    b.into_inner().unwrap().finish().unwrap();
}

fn zip_of(path: &Path, files: &[(&str, &[u8], u32)]) {
    let mut z = zip::ZipWriter::new(File::create(path).unwrap());
    for (name, data, mode) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default().unix_permissions(*mode)).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
}

#[test]
fn an_appimage_replaces_the_one_it_came_from() {
    let dir = temp("appimage");
    let target = Target { kind: Kind::AppImage, path: dir.join("Frameling.AppImage"), restart: dir.join("Frameling.AppImage") };
    fs::write(&target.path, b"\x7fELF old").unwrap();
    let new = dir.join("download.part");
    fs::write(&new, b"\x7fELF new build").unwrap();
    install_archive(&target, "0.2.0", &new, &dir.join("staged")).unwrap();
    assert_eq!(fs::read(&target.path).unwrap(), b"\x7fELF new build");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_ne!(fs::metadata(&target.path).unwrap().permissions().mode() & 0o111, 0, "still runs");
    }
    // Something that isn't a program is refused and the old one is left alone.
    let junk = dir.join("junk.part");
    fs::write(&junk, b"<html>not found</html>").unwrap();
    assert!(install_archive(&target, "0.2.0", &junk, &dir.join("staged")).is_err());
    assert_eq!(fs::read(&target.path).unwrap(), b"\x7fELF new build");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_tarball_swaps_the_program_and_the_help_pictures() {
    let dir = temp("tar");
    fs::create_dir_all(dir.join("help/sub")).unwrap();
    fs::write(dir.join("help/old.png"), b"old").unwrap();
    let target = Target { kind: Kind::Tarball, path: dir.join("frameling"), restart: dir.join("frameling") };
    fs::write(&target.path, b"old program").unwrap();
    let a = dir.join("a.tar.gz");
    let top = "frameling-0.2.0-linux-x86_64";
    tar_gz(&a, &[(&format!("{top}/frameling"), b"new program"), (&format!("{top}/help/new.png"), b"new"), (&format!("{top}/help/sub/deep.mp4"), b"deep"), (&format!("{top}/LICENSE"), b"mit")]);
    install_archive(&target, "0.2.0", &a, &dir.join("staged")).unwrap();
    assert_eq!(fs::read(&target.path).unwrap(), b"new program");
    assert_eq!(fs::read(dir.join("help/new.png")).unwrap(), b"new");
    assert_eq!(fs::read(dir.join("help/sub/deep.mp4")).unwrap(), b"deep");
    assert!(!dir.join("help/old.png").exists(), "the old pictures are gone");
    assert!(fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().contains(".old-")), "no leftovers");
    // An archive without the program changes nothing.
    let bad = dir.join("bad.tar.gz");
    tar_gz(&bad, &[("elsewhere/frameling", b"x")]);
    assert!(install_archive(&target, "0.2.0", &bad, &dir.join("staged")).is_err());
    assert_eq!(fs::read(&target.path).unwrap(), b"new program");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_windows_zip_and_a_mac_zip_go_in() {
    let dir = temp("zip");
    let target = Target { kind: Kind::WindowsZip, path: dir.join("frameling.exe"), restart: dir.join("frameling.exe") };
    fs::write(&target.path, b"old exe").unwrap();
    let a = dir.join("w.zip");
    let top = "frameling-0.2.0-windows-x86_64";
    zip_of(&a, &[(&format!("{top}/frameling.exe"), b"new exe", 0o755), (&format!("{top}/help/a.png"), b"a", 0o644)]);
    install_archive(&target, "0.2.0", &a, &dir.join("staged")).unwrap();
    assert_eq!(fs::read(&target.path).unwrap(), b"new exe");

    let app = dir.join("Frameling.app");
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::write(app.join("Contents/MacOS/frameling"), b"old").unwrap();
    let mac = Target { kind: Kind::MacZip, path: app.clone(), restart: app.clone() };
    let m = dir.join("m.zip");
    zip_of(&m, &[("Frameling.app/Contents/MacOS/frameling", b"new mac", 0o755), ("Frameling.app/Contents/Info.plist", b"plist", 0o644), ("__MACOSX/junk", b"x", 0o644)]);
    install_archive(&mac, "0.2.0", &m, &dir.join("staged-app")).unwrap();
    assert_eq!(fs::read(app.join("Contents/MacOS/frameling")).unwrap(), b"new mac");
    assert!(app.join("Contents/Info.plist").is_file());
    assert!(!dir.join("__MACOSX").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_zip_name_that_climbs_out_is_refused() {
    let dir = temp("climb");
    let m = dir.join("evil.zip");
    zip_of(&m, &[("Frameling.app/../../escaped", b"x", 0o644)]);
    let app = dir.join("Frameling.app");
    fs::create_dir_all(&app).unwrap();
    let mac = Target { kind: Kind::MacZip, path: app, restart: dir.join("Frameling.app") };
    assert!(install_archive(&mac, "0.2.0", &m, &dir.join("staged-app")).is_err());
    assert!(!dir.parent().unwrap().join("escaped").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn windows_moves_the_running_program_aside_and_back_if_it_fails() {
    let dir = temp("aside");
    let target = dir.join("frameling.exe");
    fs::write(&target, b"old").unwrap();
    let new = dir.join("new");
    fs::write(&new, b"new").unwrap();
    swap_file(&new, &target, true).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"new");
    assert_eq!(fs::read(dir.join("frameling.exe.old")).unwrap(), b"old");
    // The new file is not there: the old one comes back.
    assert!(swap_file(&dir.join("missing"), &target, true).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"new");
    let _ = fs::remove_dir_all(&dir);
}

// ---- the whole way, against a small server on this computer

/// Answers each request by its path from a table the caller builds once it knows its own address. Stops when `stop` is set.
fn serve(make: impl FnOnce(&str) -> Vec<(String, Vec<u8>)> + Send + 'static) -> (String, Arc<AtomicBool>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let routes = make(&base);
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            if flag.load(Ordering::Relaxed) {
                break;
            }
            let Ok(mut s) = conn else { continue };
            let mut line = String::new();
            let mut r = BufReader::new(s.try_clone().unwrap());
            if r.read_line(&mut line).is_err() {
                continue;
            }
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).unwrap_or(0) <= 2 {
                    break;
                }
            }
            let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
            let (status, body) = match routes.iter().find(|(p, _)| *p == path) {
                Some((_, b)) => ("200 OK", b.clone()),
                None => ("404 Not Found", b"nope".to_vec()),
            };
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(&body);
        }
    });
    (base, stop)
}

fn hang_up(base: &str, stop: &AtomicBool) {
    stop.store(true, Ordering::Relaxed);
    let _ = std::net::TcpStream::connect(base.trim_start_matches("http://"));
}

fn release_json(base: &str, version: &str, size: u64) -> Vec<u8> {
    let name = Kind::AppImage.file_name(version);
    serde_json::to_vec(&serde_json::json!([{
        "tag_name": "build-2026.12.01-abc1234", "html_url": "https://github.com/x/y/releases/tag/t", "body": "## New\n- a thing", "draft": false, "prerelease": false,
        "assets": [
            {"name": name, "size": size, "browser_download_url": format!("{base}/file")},
            {"name": sums_name(version), "size": 100, "browser_download_url": format!("{base}/sums")},
        ]
    }]))
    .unwrap()
}

fn sha(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

fn appimage_env(dir: &Path, base: &str) -> (Env, PathBuf) {
    let path = dir.join("Frameling.AppImage");
    fs::write(&path, b"\x7fELF old").unwrap();
    let env = Env { url: format!("{base}/list"), current: v("0.1.0"), target: Some(Target { kind: Kind::AppImage, path: path.clone(), restart: path.clone() }), allow_http: true };
    (env, path)
}

fn only_the_program(dir: &Path) -> bool {
    // Windows can't delete a running program, so there the old one is kept aside as `.old` until the next start.
    fs::read_dir(dir).unwrap().all(|e| {
        let n = e.unwrap().file_name().to_string_lossy().into_owned();
        n == "Frameling.AppImage" || (cfg!(windows) && n == "Frameling.AppImage.old")
    })
}

#[test]
fn check_download_verify_and_swap_end_to_end() {
    let dir = temp("e2e");
    let build = b"\x7fELF the new frameling, long enough to be a file".to_vec();
    let served = build.clone();
    let (base, stop) = serve(move |base| {
        let sums = format!("{}  {}\n", sha(&served), Kind::AppImage.file_name("0.2.0")).into_bytes();
        vec![("/list".into(), release_json(base, "0.2.0", served.len() as u64)), ("/sums".into(), sums), ("/file".into(), served)]
    });
    let (env, path) = appimage_env(&dir, &base);
    let Verdict::Offer(release) = check(&env, "", "", false).expect("the list came back") else { panic!("an offer") };
    assert_eq!(release.version.text(), "0.2.0");
    assert!(release.plan.is_some(), "{}", release.why);
    let shared = Shared::default();
    install(&env, &release, &shared).expect("installed");
    assert_eq!(fs::read(&path).unwrap(), build);
    assert_eq!(shared.done.load(Ordering::Relaxed), build.len() as u64);
    assert!(only_the_program(&dir), "no part files left");
    hang_up(&base, &stop);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_download_that_does_not_match_its_checksum_is_never_installed() {
    let dir = temp("badsum");
    let build = b"\x7fELF tampered".to_vec();
    let served = build.clone();
    let (base, stop) = serve(move |base| {
        let sums = format!("{}  {}\n", "0".repeat(64), Kind::AppImage.file_name("0.2.0")).into_bytes();
        vec![("/list".into(), release_json(base, "0.2.0", served.len() as u64)), ("/sums".into(), sums), ("/file".into(), served)]
    });
    let (env, path) = appimage_env(&dir, &base);
    let Verdict::Offer(release) = check(&env, "", "", false).unwrap() else { panic!("an offer") };
    let err = install(&env, &release, &Shared::default()).unwrap_err();
    assert!(err.to_string().contains("checksum"), "{err}");
    assert_eq!(fs::read(&path).unwrap(), b"\x7fELF old", "the old one is untouched");
    assert!(only_the_program(&dir), "the download is cleaned up");
    hang_up(&base, &stop);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_download_of_the_wrong_size_is_refused() {
    let dir = temp("size");
    let served = b"\x7fELF short".to_vec();
    let (base, stop) = serve(move |base| {
        let sums = format!("{}  {}\n", sha(&served), Kind::AppImage.file_name("0.2.0")).into_bytes();
        // GitHub lists more bytes than the server sends.
        vec![("/list".into(), release_json(base, "0.2.0", served.len() as u64 + 50)), ("/sums".into(), sums), ("/file".into(), served)]
    });
    let (env, path) = appimage_env(&dir, &base);
    let Verdict::Offer(release) = check(&env, "", "", false).unwrap() else { panic!("an offer") };
    assert!(install(&env, &release, &Shared::default()).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"\x7fELF old");
    assert!(only_the_program(&dir));
    hang_up(&base, &stop);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_cancel_stops_the_download() {
    let dir = temp("cancel");
    let served = vec![7u8; 1 << 20];
    let (base, stop) = serve(move |base| {
        let sums = format!("{}  {}\n", "1".repeat(64), Kind::AppImage.file_name("0.2.0")).into_bytes();
        vec![("/list".into(), release_json(base, "0.2.0", served.len() as u64)), ("/sums".into(), sums), ("/file".into(), served)]
    });
    let (env, path) = appimage_env(&dir, &base);
    let Verdict::Offer(release) = check(&env, "", "", false).unwrap() else { panic!("an offer") };
    let shared = Shared::default();
    shared.cancel.store(true, Ordering::Relaxed);
    let err = install(&env, &release, &shared).unwrap_err();
    assert!(err.downcast_ref::<Cancelled>().is_some(), "{err:#}");
    assert_eq!(fs::read(&path).unwrap(), b"\x7fELF old");
    assert!(only_the_program(&dir));
    hang_up(&base, &stop);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_site_that_is_down_is_quietly_offline() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    drop(l);
    let env = Env { url: format!("http://{addr}/list"), current: v("0.1.0"), target: None, allow_http: true };
    assert!(matches!(check(&env, "", "", false), Err(CheckError::Offline(_))));
    let (base, stop) = serve(|_| vec![]);
    let env = Env { url: format!("{base}/list"), ..env };
    assert!(matches!(check(&env, "", "", false), Err(CheckError::Status(404))));
    hang_up(&base, &stop);
}

#[test]
fn the_updater_is_off_unless_the_build_says_so() {
    // The test build is made without the switch (a build made with it on would flip this, which is the point of the switch).
    if option_env!("FRAMELING_UPDATES").is_none() && std::env::var_os("FRAMELING_UPDATE_URL").is_none() {
        assert!(!enabled());
    }
}

#[test]
fn the_packaging_scripts_and_the_release_job_write_the_names_the_updater_reads() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
    assert_eq!(NAME_PREFIX, "frameling-");
    assert!(read("native/packaging/linux.sh").contains("name=frameling-$version-linux-x86_64"));
    assert!(read("native/packaging/windows.sh").contains("name=frameling-$version-windows-x86_64"));
    assert!(read("native/packaging/macos.sh").contains("name=frameling-$version-macos-universal"));
    let wf = read(".github/workflows/build.yml");
    assert!(wf.contains("\"frameling-$VERSION-SHA256SUMS.txt\""), "the release job writes the checksums the updater reads");
    assert_eq!(sums_name("1.2.3"), "frameling-1.2.3-SHA256SUMS.txt");
}

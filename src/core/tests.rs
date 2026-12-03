//! Integration tests against the real 7z binary and the tar backend.
use super::job::{Choice, Ctx};
use super::ops::{self, AddSpec, ExtractOpts};
use super::util;
use std::fs;
use std::path::{Path, PathBuf};

fn fixture() -> PathBuf {
    let d = util::new_temp_dir("fixture");
    fs::create_dir_all(d.join("src/sub")).unwrap();
    fs::write(d.join("src/a.txt"), "hello").unwrap();
    fs::write(d.join("src/sub/b.txt"), "world").unwrap();
    fs::write(d.join("src/-dash.txt"), "dash").unwrap();
    d
}

fn add(dir: &Path, name: &str, fmt: &str, items: &[&str], prefix: &str, pw: &str) -> PathBuf {
    let ctx = Ctx::silent(Choice::Yes);
    let spec = AddSpec {
        archive: dir.join(name).to_string_lossy().into(),
        format: fmt.into(),
        level: 3,
        base_dir: dir.join("src").to_string_lossy().into(),
        items: items.iter().map(|s| s.to_string()).collect(),
        prefix: prefix.into(),
        password: pw.into(),
        encrypt_names: !pw.is_empty(),
        ..Default::default()
    };
    ops::add(&ctx, &spec).unwrap();
    dir.join(name)
}

fn roundtrip(fmt: &str, name: &str) {
    let d = fixture();
    let arc = add(&d, name, fmt, &["a.txt", "sub", "-dash.txt"], "", "");
    let ctx = Ctx::silent(Choice::Yes);
    let o = ops::open(&ctx, &arc).unwrap();
    assert!(o.index.get("sub/b.txt").is_some(), "{fmt}: {:?}", o.index.entries);
    assert!(o.index.get("-dash.txt").is_some());
    // add into a sub folder of the archive
    add(&d, name, fmt, &["a.txt"], "sub/deeper", "");
    let mut o2 = ops::open(&ctx, &arc).unwrap();
    assert!(o2.index.get("sub/deeper/a.txt").is_some(), "{fmt}: prefix add");
    // relative extraction of the "sub" folder contents
    let out = d.join("out");
    let opts = ExtractOpts { dest: out.to_string_lossy().into(), update: 0, overwrite: 1, paths: 0, keep_broken: false, safety: false };
    ops::extract(&ctx, &mut o2, &["sub/b.txt".into(), "sub/deeper".into()], "sub", &opts).unwrap();
    assert_eq!(fs::read_to_string(out.join("b.txt")).unwrap(), "world");
    assert_eq!(fs::read_to_string(out.join("deeper/a.txt")).unwrap(), "hello");
    assert!(fs::read_dir(&out).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(".koffer")));
    // skip-existing keeps the modified file
    fs::write(out.join("b.txt"), "local").unwrap();
    let skip = ExtractOpts { overwrite: 2, ..opts.clone() };
    ops::extract(&ctx, &mut o2, &["sub/b.txt".into()], "sub", &skip).unwrap();
    assert_eq!(fs::read_to_string(out.join("b.txt")).unwrap(), "local");
    // rename automatically
    let ren = ExtractOpts { overwrite: 3, ..opts.clone() };
    ops::extract(&ctx, &mut o2, &["sub/b.txt".into()], "sub", &ren).unwrap();
    assert!(out.join("b(1).txt").exists());
    // test
    assert!(ops::test(&ctx, &mut o2, &[]).unwrap(), "{fmt}: test");
    assert!(ops::test(&ctx, &mut o2, &["sub".into()]).unwrap(), "{fmt}: test selection");
    // rename + delete
    ops::rename(&ctx, &mut o2, "sub", "renamed").unwrap();
    let mut o3 = ops::open(&ctx, &arc).unwrap();
    assert!(o3.index.get("renamed/b.txt").is_some(), "{fmt}: rename {:?}", o3.index.entries.iter().map(|e| &e.path).collect::<Vec<_>>());
    ops::delete(&ctx, &mut o3, &["renamed".into()]).unwrap();
    let o4 = ops::open(&ctx, &arc).unwrap();
    assert!(o4.index.get("renamed").is_none() && o4.index.get("renamed/b.txt").is_none(), "{fmt}: delete");
    assert!(o4.index.get("a.txt").is_some());
    drop(o);
}

#[test]
fn roundtrip_7z() { roundtrip("7z", "t.7z"); }
#[test]
fn roundtrip_zip() { roundtrip("zip", "t.zip"); }
#[test]
fn roundtrip_targz() { roundtrip("tar.gz", "t.tar.gz"); }
#[test]
fn roundtrip_tarzst() { roundtrip("tar.zst", "t.tar.zst"); }

#[test]
fn password_flow() {
    let d = fixture();
    let arc = add(&d, "p.7z", "7z", &["a.txt"], "", "s3cret");
    // no password -> listing asks; we answer wrong then right
    let tries = std::sync::Mutex::new(vec!["wrong".to_string(), "s3cret".to_string()]);
    let ctx = Ctx::new(Box::new(|_, _| {}), Box::new(move |_, _| tries.lock().unwrap().pop().map(|_| String::new()).and(None).or(None)), Box::new(|_| (Choice::Yes, None)));
    assert!(matches!(ops::open(&ctx, &arc), Err(super::job::OpError::Cancelled)));
    let answers = std::sync::Mutex::new(vec!["s3cret".to_string(), "wrong".to_string()]);
    let ctx = Ctx::new(Box::new(|_, _| {}), Box::new(move |_, _| answers.lock().unwrap().pop()), Box::new(|_| (Choice::Yes, None)));
    let mut o = ops::open(&ctx, &arc).unwrap();
    assert!(o.props.headers_encrypted);
    let out = d.join("pout");
    let opts = ExtractOpts { dest: out.to_string_lossy().into(), update: 0, overwrite: 1, paths: 1, keep_broken: false, safety: false };
    ops::extract(&ctx, &mut o, &[], "", &opts).unwrap();
    assert_eq!(fs::read_to_string(out.join("a.txt")).unwrap(), "hello");
}

#[test]
fn smart_extract_destination() {
    use super::entry::{Entry, Index};
    let d = util::new_temp_dir("smart");
    let arc = d.join("photos.tar.gz");
    let one = Index::new(vec![Entry { path: "photos/a.jpg".into(), ..Default::default() }]);
    assert_eq!(ops::smart_dest(&one, &arc), d, "single top-level folder goes next to the archive");
    let single_file = Index::new(vec![Entry { path: "a.jpg".into(), ..Default::default() }]);
    assert_eq!(ops::smart_dest(&single_file, &arc), d, "single file goes next to the archive");
    let many = Index::new(vec![
        Entry { path: "a.jpg".into(), ..Default::default() },
        Entry { path: "b.jpg".into(), ..Default::default() },
    ]);
    assert_eq!(ops::smart_dest(&many, &arc), d.join("photos"), "several items get their own folder");
    fs::create_dir_all(d.join("photos")).unwrap();
    assert_eq!(ops::smart_dest(&many, &arc), d.join("photos(1)"), "never mixes into an existing folder");
}

#[test]
fn free_space_check() {
    let d = util::new_temp_dir("space");
    assert!(util::free_space(&d).unwrap() > 0);
    assert!(util::check_space(1, &d).is_ok());
    let err = util::check_space(u64::MAX / 2, &d).unwrap_err();
    assert!(err.starts_with("Not enough free space"), "{err}");
}

#[test]
fn convert_zip_to_tar_zst_and_7z() {
    let d = fixture();
    let zip = add(&d, "c.zip", "zip", &["a.txt", "sub"], "", "");
    let ctx = Ctx::silent(Choice::Yes);
    let before: Vec<String> = { let mut v: Vec<String> = ops::open(&ctx, &zip).unwrap().index.entries.iter().filter(|e| !e.is_dir).map(|e| e.path.clone()).collect(); v.sort(); v };
    for fmt in ["tar.zst", "7z"] {
        let out = ops::convert(&ctx, &zip, &ops::ConvertSpec { format: fmt.into(), level: 3, ..Default::default() }).unwrap();
        assert!(out.to_string_lossy().ends_with(&format!("c.{fmt}")), "{}", out.display());
        let mut after: Vec<String> = ops::open(&ctx, &out).unwrap().index.entries.iter().filter(|e| !e.is_dir).map(|e| e.path.clone()).collect();
        after.sort();
        assert_eq!(before, after, "{fmt}: same files after converting");
    }
    assert!(zip.exists(), "original kept unless asked");
    // converting again never overwrites: c(1).7z
    let again = ops::convert(&ctx, &zip, &ops::ConvertSpec { format: "7z".into(), level: 1, ..Default::default() }).unwrap();
    assert!(again.to_string_lossy().ends_with("c(1).7z"));
}

#[test]
fn self_extracting_sh_runs() {
    let d = fixture();
    let sfx = add(&d, "pack.sh", "sfx", &["a.txt", "sub"], "", "");
    use std::os::unix::fs::PermissionsExt;
    assert!(fs::metadata(&sfx).unwrap().permissions().mode() & 0o111 != 0, "executable");
    // default destination: a folder named after the script, next to it
    let st = std::process::Command::new("sh").arg(&sfx).output().unwrap();
    assert!(st.status.success(), "{}", String::from_utf8_lossy(&st.stderr));
    assert_eq!(fs::read_to_string(d.join("pack/a.txt")).unwrap(), "hello");
    assert_eq!(fs::read_to_string(d.join("pack/sub/b.txt")).unwrap(), "world");
    // explicit destination
    let out = d.join("elsewhere");
    let st = std::process::Command::new("sh").arg(&sfx).arg(&out).output().unwrap();
    assert!(st.status.success());
    assert!(out.join("sub/b.txt").exists());
}

#[test]
fn par2_protect_and_repair() {
    if util::par2().is_none() {
        eprintln!("skipping: par2 is not installed");
        return;
    }
    let d = fixture();
    // incompressible, so the archive really is ~200 KB and 1 KB of damage stays within 10% redundancy
    let mut x: u32 = 2463534242;
    let data: Vec<u8> = (0..200_000).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect();
    fs::write(d.join("src/big.bin"), data).unwrap();
    let arc = add(&d, "p.zip", "zip", &["big.bin", "a.txt"], "", "");
    assert!(fs::metadata(&arc).unwrap().len() > 150_000, "archive should not have compressed the noise away");
    let ctx = Ctx::silent(Choice::Yes);
    let index = ops::protect(&ctx, &arc, 10).unwrap();
    assert!(index.exists());
    // damage 1 KB in the middle of the archive
    let mut bytes = fs::read(&arc).unwrap();
    let mid = bytes.len() / 2;
    for b in &mut bytes[mid..mid + 1024] {
        *b ^= 0xFF;
    }
    fs::write(&arc, bytes).unwrap();
    let mut broken = ops::open(&ctx, &arc).unwrap();
    assert!(!ops::test(&ctx, &mut broken, &[]).unwrap(), "damage is detected");
    ops::repair(&ctx, &arc).unwrap();
    let mut fixed = ops::open(&ctx, &arc).unwrap();
    assert!(ops::test(&Ctx::silent(Choice::Yes), &mut fixed, &[]).unwrap(), "repaired archive tests clean");
}

#[test]
fn safety_report_flags_dangerous_archives() {
    use super::entry::{Entry, Index};
    let e = |p: &str, size: u64, packed: u64, attrs: &str| Entry { path: p.into(), size, packed: Some(packed), attrs: attrs.into(), ..Default::default() };
    // harmless
    let ok = Index::new(vec![e("docs/a.txt", 10, 5, "-rw-r--r--")]);
    assert_eq!(ops::safety_report(&ok, &[]), (false, vec![]));
    // programs alone are a note, not a reason to stop
    let prog = Index::new(vec![e("tool/run.sh", 10, 5, "-rwxr-xr-x")]);
    let (serious, lines) = ops::safety_report(&prog, &[]);
    assert!(!serious && lines.len() == 1 && lines[0].contains("program"));
    // escaping paths, launchers and a bomb are serious
    for bad in [
        Index::new(vec![e("../../.bashrc", 10, 5, "")]),
        Index::new(vec![e("/etc/x", 10, 5, "")]),
        Index::new(vec![e("Invoice.pdf.desktop", 10, 5, "")]),
        Index::new(vec![e("zeros.bin", 10 << 30, 10 << 20, "")]),
    ] {
        let (serious, lines) = ops::safety_report(&bad, &[]);
        assert!(serious, "{lines:?}");
    }
    // with safety on, a "no" answer cancels the extraction
    let d = fixture();
    fs::write(d.join("src/Invoice.pdf.desktop"), "[Desktop Entry]").unwrap();
    let arc = add(&d, "s.zip", "zip", &["Invoice.pdf.desktop"], "", "");
    let refuse = Ctx::silent(Choice::Yes).with_confirm(Box::new(|_, _| false));
    let mut o = ops::open(&refuse, &arc).unwrap();
    let opts = ExtractOpts { dest: d.join("sout").to_string_lossy().into(), update: 0, overwrite: 1, paths: 1, keep_broken: false, safety: true };
    assert!(matches!(ops::extract(&refuse, &mut o, &[], "", &opts), Err(super::job::OpError::Cancelled)));
    assert!(!d.join("sout").exists(), "refusing leaves no trace, not even the destination folder");
    let accept = Ctx::silent(Choice::Yes);
    ops::extract(&accept, &mut o, &[], "", &opts).unwrap();
    assert!(d.join("sout/Invoice.pdf.desktop").exists());
}

#[test]
fn zip_comment_set_and_clear() {
    let d = fixture();
    let zip = add(&d, "cm.zip", "zip", &["a.txt", "sub"], "", "");
    let ctx = Ctx::silent(Choice::Yes);
    assert!(ops::comment_supported(&zip));
    ops::set_comment(&ctx, &zip, "First line\nSecond line").unwrap();
    let mut o = ops::open(&ctx, &zip).unwrap();
    assert_eq!(o.props.comment, "First line\nSecond line");
    assert!(ops::test(&ctx, &mut o, &[]).unwrap(), "archive still valid after adding a comment");
    ops::set_comment(&ctx, &zip, "short").unwrap();
    assert_eq!(ops::open(&ctx, &zip).unwrap().props.comment, "short", "replacing a longer comment truncates correctly");
    ops::set_comment(&ctx, &zip, "").unwrap();
    let mut o = ops::open(&ctx, &zip).unwrap();
    assert_eq!(o.props.comment, "");
    assert!(ops::test(&ctx, &mut o, &[]).unwrap());
    let seven = add(&d, "cm.7z", "7z", &["a.txt"], "", "");
    assert!(!ops::comment_supported(&seven));
    assert!(ops::set_comment(&ctx, &seven, "x").is_err());
}

#[test]
fn volume_sets_open_from_any_part_and_join() {
    let d = fixture();
    // incompressible data so 7-Zip really splits it
    let mut x: u32 = 12345;
    let data: Vec<u8> = (0..300_000).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect();
    fs::write(d.join("src/noise.bin"), &data).unwrap();
    let ctx = Ctx::silent(Choice::Yes);
    ops::add(&ctx, &AddSpec { archive: d.join("v.7z").to_string_lossy().into(), format: "7z".into(), level: 0, base_dir: d.join("src").to_string_lossy().into(), items: vec!["noise.bin".into()], volume: "100000".into(), ..Default::default() }).unwrap();
    let set = ops::volume_set(&d.join("v.7z.002"));
    assert!(set.len() >= 3, "{set:?}");
    assert_eq!(ops::first_volume(&d.join("v.7z.003")), d.join("v.7z.001"));
    let o = ops::open(&ctx, &ops::first_volume(&d.join("v.7z.002"))).unwrap();
    assert_eq!(o.index.get("noise.bin").unwrap().size, 300_000);
    let joined = ops::join_volumes(&ctx, &d.join("v.7z.002")).unwrap();
    assert_eq!(joined, d.join("v.7z"));
    let mut j = ops::open(&ctx, &joined).unwrap();
    assert!(ops::test(&ctx, &mut j, &[]).unwrap(), "joined archive is valid");
    // RAR-style names
    for n in ["r.part01.rar", "r.part02.rar", "r.part03.rar"] {
        fs::write(d.join(n), "").unwrap();
    }
    assert_eq!(ops::first_volume(&d.join("r.part03.rar")), d.join("r.part01.rar"));
    assert_eq!(ops::volume_set(&d.join("r.part02.rar")).len(), 3);
    assert!(ops::join_volumes(&ctx, &d.join("r.part02.rar")).is_err());
    assert_eq!(ops::first_volume(&d.join("plain.zip")), d.join("plain.zip"));
}

fn set_mtime(p: &Path, secs_ago: u64) -> std::time::SystemTime {
    let t = std::time::SystemTime::now() - std::time::Duration::from_secs(secs_ago);
    fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
    fs::metadata(p).unwrap().modified().unwrap()
}

#[test]
fn archive_time_options() {
    let d = fixture();
    let newest = set_mtime(&d.join("src/a.txt"), 3600);
    set_mtime(&d.join("src/sub/b.txt"), 7200);
    let ctx = Ctx::silent(Choice::Yes);
    let mk = |name: &str, items: &[&str], t: u8| {
        ops::add(&ctx, &AddSpec { archive: d.join(name).to_string_lossy().into(), format: "zip".into(), level: 3, base_dir: d.join("src").to_string_lossy().into(), items: items.iter().map(|s| s.to_string()).collect(), archive_time: t, ..Default::default() }).unwrap();
        fs::metadata(d.join(name)).unwrap().modified().unwrap()
    };
    assert_eq!(mk("newest.zip", &["a.txt", "sub"], 1), newest, "archive gets the newest file's time");
    let now_ish = mk("now.zip", &["a.txt"], 0);
    assert!(now_ish > newest, "default: current time");
    // keep original: age the archive, add to it, time stays
    let old = set_mtime(&d.join("now.zip"), 86400);
    assert_eq!(mk("now.zip", &["sub"], 2), old, "adding with 'keep original' keeps the archive's time");
}

#[test]
fn backup_before_modifying() {
    let d = fixture();
    let zip = add(&d, "bk.zip", "zip", &["a.txt", "sub"], "", "");
    let ctx = Ctx::silent(Choice::Yes);
    ops::set_backup(true);
    let mut o = ops::open(&ctx, &zip).unwrap();
    let r = ops::delete(&ctx, &mut o, &["a.txt".into()]);
    ops::set_backup(false);
    r.unwrap();
    let bak = ops::backup_path(&zip);
    assert!(bak.ends_with("bk.zip.bak"));
    assert!(ops::open(&ctx, &bak).unwrap().index.get("a.txt").is_some(), "the backup still has the deleted entry");
    assert!(ops::open(&ctx, &zip).unwrap().index.get("a.txt").is_none());
}

#[test]
fn builtin_zip_reader_matches_7zip_and_falls_back() {
    use super::{sevenzip, zipfmt};
    let d = fixture();
    fs::create_dir_all(d.join("src/empty dir")).unwrap();
    fs::write(d.join("src/ünïcode ñame.txt"), "unicode").unwrap();
    let zip = add(&d, "z.zip", "zip", &["a.txt", "sub", "empty dir", "ünïcode ñame.txt"], "", "");
    // listing: built-in reader and 7-Zip agree on paths, sizes and CRCs
    let (mine, _) = zipfmt::list(&zip).unwrap();
    let ctx = Ctx::silent(Choice::Yes);
    let (theirs, _) = sevenzip::list(&ctx, util::seven_zip().unwrap(), &zip, None).unwrap();
    let key = |v: &Vec<super::entry::Entry>| {
        let mut k: Vec<(String, bool, u64, String)> = v.iter().map(|e| (super::entry::normalize(&e.path), e.is_dir, e.size, e.crc.to_uppercase())).collect();
        k.sort();
        k
    };
    assert_eq!(key(&mine), key(&theirs));
    // extraction and test through the built-in reader
    let mut o = ops::open(&ctx, &zip).unwrap();
    assert!(ops::test(&ctx, &mut o, &[]).unwrap());
    let out = d.join("zout");
    let opts = ExtractOpts { dest: out.to_string_lossy().into(), update: 0, overwrite: 1, paths: 1, keep_broken: false, safety: false };
    ops::extract(&ctx, &mut o, &[], "", &opts).unwrap();
    assert_eq!(fs::read_to_string(out.join("ünïcode ñame.txt")).unwrap(), "unicode");
    assert!(out.join("empty dir").is_dir());
    // a damaged entry is caught by the CRC check
    let mut bytes = fs::read(&zip).unwrap();
    let pos = bytes.windows(5).position(|w| w == b"hello").expect("stored data");
    bytes[pos] = b'J';
    fs::write(d.join("bad.zip"), bytes).unwrap();
    let mut bad = ops::open(&ctx, &d.join("bad.zip")).unwrap();
    let silent = Ctx::silent(Choice::Yes);
    assert!(!ops::test(&silent, &mut bad, &[]).unwrap(), "CRC mismatch is reported");
    // encrypted entries: listed by the built-in reader, extracted by 7-Zip with the password
    let enc = add(&d, "e.zip", "zip", &["a.txt"], "", "pw1");
    let (list, _) = zipfmt::list(&enc).unwrap();
    assert!(list.iter().any(|e| e.encrypted));
    let answers = std::sync::Mutex::new(vec!["pw1".to_string()]);
    let ask = Ctx::new(Box::new(|_, _| {}), Box::new(move |_, _| answers.lock().unwrap().pop()), Box::new(|_| (Choice::Yes, None)));
    let mut eo = ops::open(&ask, &enc).unwrap();
    let eout = d.join("eout");
    ops::extract(&ask, &mut eo, &[], "", &ExtractOpts { dest: eout.to_string_lossy().into(), ..opts.clone() }).unwrap();
    assert_eq!(fs::read_to_string(eout.join("a.txt")).unwrap(), "hello");
}

#[test]
fn failed_temporary_extraction_leaves_nothing_behind() {
    let d = fixture();
    let enc = add(&d, "locked.7z", "7z", &["a.txt"], "", "secret");
    // no password available: the temporary extraction fails
    let ctx = Ctx::silent(Choice::Yes);
    let mut o = ops::open(&Ctx::new(Box::new(|_, _| {}), Box::new(|_, _| Some("secret".into())), Box::new(|_| (Choice::Yes, None))), &enc).unwrap();
    o.password = None;
    let views = || fs::read_dir(util::temp_root()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("view-")).count();
    let before = views();
    assert!(ops::extract_temp(&ctx, &mut o, &["a.txt".into()]).is_err());
    assert_eq!(views(), before, "the half-made temporary folder was removed");
}


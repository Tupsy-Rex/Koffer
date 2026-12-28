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
fn rar_created_without_the_rar_tool() {
    // new archives come from the built-in Rawr writer when `rar` is missing (and from `rar` otherwise)
    for (name, pw) in [("t.rar", ""), ("p.rar", "s3cret")] {
        let d = fixture();
        let arc = add(&d, name, "rar", &["a.txt", "sub", "-dash.txt"], "", pw);
        let pw = pw.to_string();
        let answers = std::sync::Mutex::new(vec![pw.clone()]);
        let ctx = Ctx::new(Box::new(|_, _| {}), Box::new(move |_, _| answers.lock().unwrap().first().cloned()), Box::new(|_| (Choice::Yes, None)));
        let mut o = ops::open(&ctx, &arc).unwrap();
        assert!(o.index.get("sub/b.txt").is_some(), "{name}: {:?}", o.index.entries);
        assert!(o.index.get("-dash.txt").is_some());
        let out = d.join("out");
        let opts = ExtractOpts { dest: out.to_string_lossy().into(), update: 0, overwrite: 1, paths: 1, keep_broken: false, safety: false };
        ops::extract(&ctx, &mut o, &[], "", &opts).unwrap();
        assert_eq!(fs::read_to_string(out.join("a.txt")).unwrap(), "hello");
        assert_eq!(fs::read_to_string(out.join("sub/b.txt")).unwrap(), "world");
        assert!(ops::test(&ctx, &mut o, &[]).unwrap(), "{name}: test");
    }
}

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


/// The extraction preview must predict what extraction really does: for every combination of
/// update and overwrite mode, the files it says are new / renamed appear, the ones it says are
/// replaced change, and nothing else is touched.
#[test]
fn extract_plan_matches_real_extraction() {
    use ops::PlanAction;
    use std::collections::BTreeMap;
    use std::time::{Duration, SystemTime};
    let d = util::new_temp_dir("plan");
    let src = d.join("src");
    for (p, text) in [("docs/a.txt", "A"), ("docs/b.txt", "B"), ("docs/sub/c.txt", "C"), ("top.txt", "T"), ("block/inner.txt", "I"), ("clash.txt", "X")] {
        fs::create_dir_all(src.join(p).parent().unwrap()).unwrap();
        fs::write(src.join(p), text).unwrap();
    }
    let arc = add(&d, "plan.tar", "tar", &["docs", "top.txt", "block", "clash.txt"], "", "");
    let ctx = Ctx::silent(Choice::Yes); // "ask" answers Yes, so asked files get replaced
    let set_time = |p: &Path, t: SystemTime| fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
    let fresh_dest = |name: &str| -> PathBuf {
        let dest = d.join(name);
        fs::create_dir_all(dest.join("docs")).unwrap();
        fs::write(dest.join("docs/a.txt"), "old").unwrap(); // older than the archive's copy
        set_time(&dest.join("docs/a.txt"), SystemTime::UNIX_EPOCH + Duration::from_secs(946_684_800));
        fs::write(dest.join("docs/b.txt"), "newer").unwrap(); // newer than the archive's copy
        set_time(&dest.join("docs/b.txt"), SystemTime::now() + Duration::from_secs(86_400 * 365));
        fs::write(dest.join("block"), "a file where the archive has a folder").unwrap();
        fs::create_dir_all(dest.join("clash.txt")).unwrap(); // a folder where the archive has a file
        dest
    };
    fn snapshot(root: &Path) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (rel, path, _) in super::hashing::collect_files(root, &[String::new()]) {
            out.insert(rel.trim_start_matches('/').to_string(), fs::read_to_string(path).unwrap_or_default());
        }
        out
    }
    let mut case = 0;
    for update in 0..3u8 {
        for overwrite in 0..4u8 {
            case += 1;
            let dest = fresh_dest(&format!("dest{case}"));
            let o = ExtractOpts { dest: dest.to_string_lossy().into(), update, overwrite, paths: 0, keep_broken: false, safety: false };
            let mut arc_o = ops::open(&ctx, &arc).unwrap();
            let plan = ops::plan_extract(&arc_o.index, &[], "", &o);
            let before = snapshot(&dest);
            ops::extract(&ctx, &mut arc_o, &[], "", &o).unwrap();
            let after = snapshot(&dest);
            let created: Vec<&String> = after.keys().filter(|k| !before.contains_key(*k)).collect();
            let changed: Vec<&String> = before.keys().filter(|k| after.get(*k) != before.get(*k)).collect();
            let what = format!("update {update}, overwrite {overwrite}: {plan:?}\ncreated {created:?}\nchanged {changed:?}");
            assert_eq!(created.len(), plan.new + plan.rename, "{what}");
            assert_eq!(changed.len(), plan.replace + plan.ask, "{what}");
            assert_eq!(plan.new + plan.replace + plan.ask + plan.rename + plan.skip + plan.problem, 6, "{what}");
            // the file in the way of the "block" folder is always a problem; a folder in the way
            // of clash.txt is one too, unless it is renamed
            assert!(plan.rows.iter().any(|r| r.path == "block/inner.txt" && r.action == PlanAction::Problem), "{what}");
            // (with "update", the just-made folder counts as newer, so the file is skipped instead)
            let clash = plan.rows.iter().find(|r| r.path == "clash.txt").unwrap().action;
            let want = if update >= 1 { PlanAction::Skip } else if overwrite == 3 { PlanAction::Rename } else { PlanAction::Problem };
            assert_eq!(clash, want, "{what}");
            // "update" leaves the newer local b.txt alone
            if update >= 1 {
                assert_eq!(after["docs/b.txt"], "newer", "{what}");
                assert_eq!(plan.rows.iter().find(|r| r.path == "docs/b.txt").unwrap().action, PlanAction::Skip, "{what}");
            }
            // only existing folders get files merged in: docs
            if update < 2 && overwrite != 2 {
                assert_eq!(plan.merged_folders, 1, "{what}");
            }
        }
    }
    // a sub folder, relative to the current folder: lands without the "docs/" prefix
    let dest = fresh_dest("rel");
    fs::write(dest.join("a.txt"), "here").unwrap();
    let o = ExtractOpts { dest: dest.to_string_lossy().into(), update: 0, overwrite: 0, paths: 0, keep_broken: false, safety: false };
    let arc_o = ops::open(&ctx, &arc).unwrap();
    let plan = ops::plan_extract(&arc_o.index, &["docs/a.txt".into(), "docs/sub".into()], "docs", &o);
    assert_eq!((plan.ask, plan.new), (1, 1), "{plan:?}");
    assert_eq!(plan.rows[0].path, "a.txt");
    assert_eq!(plan.rows[0].old_size, Some(4));
    // no paths: two files named a.txt meet at the destination
    fs::create_dir_all(src.join("other")).unwrap();
    fs::write(src.join("other/a.txt"), "other").unwrap();
    let arc2 = add(&d, "dupe.tar", "tar", &["docs", "other"], "", "");
    let empty = d.join("empty");
    let o = ExtractOpts { dest: empty.to_string_lossy().into(), update: 0, overwrite: 1, paths: 2, keep_broken: false, safety: false };
    let plan = ops::plan_extract(&ops::open(&ctx, &arc2).unwrap().index, &[], "", &o);
    assert_eq!((plan.new, plan.replace), (3, 1), "{plan:?}");
    assert!(plan.rows.iter().any(|r| r.path == "a.txt" && r.reason.contains("another file")), "{plan:?}");
}

#[test]
fn precompressed_files_are_detected_by_name_and_content() {
    assert!(util::is_precompressed("Holiday.JPG", b""));
    assert!(util::is_precompressed("film", b"\0\0\0\x18ftypmp42\0\0\0\0"));
    assert!(util::is_precompressed("backup.dat", b"7z\xBC\xAF\x27\x1C\0\x04"));
    assert!(util::is_precompressed("noext", b"\x89PNG\r\n\x1A\n\0\0"));
    assert!(!util::is_precompressed("notes.txt", b"hello world, this"));
    assert!(!util::is_precompressed("data.bin", b"\0\0\0\0\0\0\0\0\0\0\0\0"));
    assert!(!util::is_precompressed("archive.tar", b"anything"));
}

#[test]
fn media_and_archives_are_stored_without_recompressing() {
    let d = fixture();
    let mut x: u32 = 777;
    let noise: Vec<u8> = (0..200_000).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect();
    fs::write(d.join("src/sub/photo.jpg"), &noise).unwrap();
    let mut clip = b"\0\0\0\x18ftypisom".to_vec();
    clip.extend_from_slice(&noise[..50_000]);
    fs::write(d.join("src/clip"), &clip).unwrap();
    fs::write(d.join("src/big.txt"), "compress me ".repeat(20_000)).unwrap();
    let ctx = Ctx::silent(Choice::Yes);
    for (name, fmt, stored, pw, update) in [
        ("s.7z", "7z", "Copy", "", 0u8),
        ("s.zip", "zip", "Store", "", 0),
        ("p.7z", "7z", "Copy", "secret", 0),
        ("y.7z", "7z", "Copy", "", 3),
    ] {
        let spec = AddSpec {
            archive: d.join(name).to_string_lossy().into(),
            format: fmt.into(),
            level: 5,
            solid: true,
            update,
            base_dir: d.join("src").to_string_lossy().into(),
            items: vec!["a.txt".into(), "sub".into(), "clip".into(), "big.txt".into()],
            prefix: "pre".into(),
            password: pw.into(),
            encrypt_names: !pw.is_empty(),
            store_compressed: true,
            ..Default::default()
        };
        ops::add(&ctx, &spec).unwrap();
        if update == 3 {
            ops::add(&ctx, &spec).unwrap(); // synchronizing again keeps everything
        }
        let pw_owned = pw.to_string();
        let ctx = Ctx::new(Box::new(|_, _| {}), Box::new(move |_, _| Some(pw_owned.clone())), Box::new(|_| (Choice::Yes, None)));
        let mut o = ops::open(&ctx, &d.join(name)).unwrap();
        let method = |p: &str| o.index.get(p).unwrap_or_else(|| panic!("{name}: {p} missing: {:?}", o.index.entries)).method.clone();
        for p in ["pre/sub/photo.jpg", "pre/clip"] {
            assert!(method(p).starts_with(stored), "{name}: {p} is {}", method(p));
        }
        // ZIP stores tiny files itself when deflating would make them bigger
        let compressed: &[&str] = if fmt == "zip" { &["pre/big.txt"] } else { &["pre/big.txt", "pre/a.txt", "pre/sub/b.txt"] };
        for &p in compressed {
            assert!(!method(p).starts_with(stored), "{name}: {p} should be compressed, is {}", method(p));
        }
        assert!(ops::test(&ctx, &mut o, &[]).unwrap(), "{name} tests fine");
        let out = d.join(format!("out-{name}"));
        ops::extract_raw(&ctx, &mut o, &[], &out).unwrap();
        assert_eq!(fs::read(out.join("pre/sub/photo.jpg")).unwrap(), noise, "{name}");
        assert_eq!(fs::read(out.join("pre/clip")).unwrap(), clip, "{name}");
        assert_eq!(fs::read_to_string(out.join("pre/sub/b.txt")).unwrap(), "world", "{name}");
    }
    // without the option everything goes through the compressor
    let plain = add(&d, "plain.7z", "7z", &["sub"], "", "");
    let o = ops::open(&ctx, &plain).unwrap();
    assert!(!o.index.get("sub/photo.jpg").unwrap().method.starts_with("Copy"));
}

#[test]
fn entries_move_into_other_folders_of_the_archive() {
    let d = util::new_temp_dir("move");
    for f in ["docs/a.txt", "docs/sub/b.txt", "other/a.txt", "top.txt"] {
        fs::create_dir_all(d.join("src").join(f).parent().unwrap()).unwrap();
        fs::write(d.join("src").join(f), f).unwrap();
    }
    let ctx = Ctx::silent(Choice::Yes);
    for name in ["m.7z", "m.zip", "m.tar.zst"] {
        let fmt = name.trim_start_matches("m.");
        let arc = add(&d, name, fmt, &["docs", "other", "top.txt"], "", "");
        let mut o = ops::open(&ctx, &arc).unwrap();
        let moved = ops::move_entries(&ctx, &mut o, &["top.txt".into(), "docs/sub".into()], "other").unwrap();
        assert_eq!(moved, ["other/top.txt", "other/sub"], "{name}");
        let mut o = ops::open(&ctx, &arc).unwrap();
        for p in ["other/top.txt", "other/sub/b.txt", "other/a.txt", "docs/a.txt"] {
            assert!(o.index.get(p).is_some(), "{name}: {p} missing after the move: {:?}", o.index.entries);
        }
        for p in ["top.txt", "docs/sub", "docs/sub/b.txt"] {
            assert!(o.index.get(p).is_none(), "{name}: {p} still there");
        }
        // refused before anything changes
        let err = |r: super::job::OpResult<Vec<String>>| format!("{:?}", r.unwrap_err());
        assert!(err(ops::move_entries(&ctx, &mut o, &["other".into()], "other/sub")).contains("into itself"), "{name}");
        assert!(err(ops::move_entries(&ctx, &mut o, &["docs/a.txt".into()], "nowhere")).contains("not a folder"), "{name}");
        assert!(err(ops::move_entries(&ctx, &mut o, &["docs/a.txt".into()], "other")).contains("already exists"), "{name}");
        assert!(o.index.get("docs/a.txt").is_some());
        // already in that folder: nothing to do
        assert!(ops::move_entries(&ctx, &mut o, &["docs/a.txt".into()], "docs").unwrap().is_empty());
        // up to the top folder
        assert_eq!(ops::move_entries(&ctx, &mut o, &["other/sub/b.txt".into()], "").unwrap(), ["b.txt"]);
        let mut o = ops::open(&ctx, &arc).unwrap();
        assert!(o.index.get("b.txt").is_some() && o.index.get("other/sub/b.txt").is_none(), "{name}");
        assert!(ops::test(&ctx, &mut o, &[]).unwrap(), "{name} still tests fine");
        let out = d.join(format!("out-{name}"));
        ops::extract_raw(&ctx, &mut o, &[], &out).unwrap();
        assert_eq!(fs::read_to_string(out.join("other/top.txt")).unwrap(), "top.txt", "{name}");
        assert_eq!(fs::read_to_string(out.join("b.txt")).unwrap(), "docs/sub/b.txt", "{name}");
        assert_eq!(fs::read_to_string(out.join("docs/a.txt")).unwrap(), "docs/a.txt", "{name}");
    }
}

#[test]
fn single_entries_are_read_into_memory() {
    let d = fixture();
    fs::write(d.join("src/sub/long.txt"), "x".repeat(100_000)).unwrap();
    let ctx = Ctx::silent(Choice::Yes);
    for (name, fmt, temp) in [("r.zip", "zip", false), ("r.tar", "tar", false), ("r.tar.zst", "tar.zst", false), ("r.tar.gz", "tar.gz", false), ("r.7z", "7z", true)] {
        let arc = add(&d, name, fmt, &["a.txt", "sub"], "", "");
        let mut o = ops::open(&ctx, &arc).unwrap();
        let mut got = std::collections::BTreeMap::new();
        let wanted = ["sub/long.txt".to_string(), "a.txt".into(), "sub".into(), "missing.txt".into()];
        let used_temp = ops::read_entries(&ctx, &mut o, &wanted, 1000, &mut |p, data, size| {
            got.insert(p.to_string(), (data, size));
        })
        .unwrap();
        assert_eq!(used_temp, temp, "{name}: only formats without a built-in reader need a temporary folder");
        assert_eq!(got.keys().cloned().collect::<Vec<_>>(), ["a.txt", "sub/long.txt"], "{name}: folders and missing names are skipped");
        assert_eq!(got["a.txt"], (b"hello".to_vec(), 5), "{name}");
        let (long, size) = &got["sub/long.txt"];
        assert_eq!((long.len(), *size), (1000, 100_000), "{name}: at most `limit` bytes, with the whole size");
    }
    // an encrypted ZIP entry goes through 7-Zip with the archive's password
    let enc = add(&d, "e.zip", "zip", &["a.txt"], "", "pw");
    let mut o = ops::open(&ctx, &enc).unwrap();
    o.password = Some("pw".into());
    let mut data = vec![];
    assert!(ops::read_entries(&ctx, &mut o, &["a.txt".into()], 1 << 20, &mut |_, d, _| data = d).unwrap());
    assert_eq!(data, b"hello");
}

#[test]
fn archives_inside_archives_open_from_memory() {
    let d = fixture();
    let ctx = Ctx::silent(Choice::Yes);
    let mk = |archive: &Path, fmt: &str, base: &Path, items: &[&str]| {
        ops::add(&ctx, &AddSpec { archive: archive.to_string_lossy().into(), format: fmt.into(), level: 3, base_dir: base.to_string_lossy().into(), items: items.iter().map(|s| s.to_string()).collect(), ..Default::default() }).unwrap();
    };
    // outer.zip / photos.tar.zst / deep.zip / a.txt, and a 7z next to the tar
    let lvl = d.join("lvl");
    fs::create_dir_all(&lvl).unwrap();
    mk(&lvl.join("deep.zip"), "zip", &d.join("src"), &["a.txt", "sub"]);
    fs::write(lvl.join("note.txt"), "note").unwrap();
    mk(&lvl.join("photos.tar.zst"), "tar.zst", &lvl, &["deep.zip", "note.txt"]);
    mk(&lvl.join("other.7z"), "7z", &d.join("src"), &["a.txt"]);
    mk(&d.join("outer.zip"), "zip", &lvl, &["photos.tar.zst", "other.7z"]);

    let mut outer = ops::open(&ctx, &d.join("outer.zip")).unwrap();
    let (mut tar, in_memory) = ops::open_nested(&ctx, &mut outer, "photos.tar.zst").unwrap();
    assert!(in_memory && !tar.path.exists(), "the tar inside the ZIP is opened from memory: {}", tar.path.display());
    assert!(tar.index.get("deep.zip").is_some() && tar.index.get("note.txt").is_some(), "{:?}", tar.index.entries);
    let (mut deep, in_memory) = ops::open_nested(&ctx, &mut tar, "deep.zip").unwrap();
    assert!(in_memory && !deep.path.exists(), "two levels deep, still nothing on disk");
    let mut text = vec![];
    assert!(!ops::read_entries(&ctx, &mut deep, &["sub/b.txt".into()], 100, &mut |_, data, _| text = data).unwrap());
    assert_eq!(text, b"world");
    assert!(ops::test(&ctx, &mut deep, &[]).unwrap(), "testing works from memory");
    let out = d.join("out");
    ops::extract_raw(&ctx, &mut deep, &[], &out).unwrap();
    assert_eq!(fs::read_to_string(out.join("a.txt")).unwrap(), "hello");
    assert!(!deep.path.exists() && !tar.path.exists(), "reading, testing and extracting write no temporary archive");

    // other formats inside are extracted to a temporary file, as before
    let (seven, in_memory) = ops::open_nested(&ctx, &mut outer, "other.7z").unwrap();
    assert!(!in_memory && seven.path.exists() && seven.index.get("a.txt").is_some());

    // changing an archive held in memory writes it out first (7-Zip and the tar writer need a file)
    ops::delete(&ctx, &mut tar, &["note.txt".into()]).unwrap();
    assert!(tar.path.exists());
    let tar2 = ops::open(&ctx, &tar.path).unwrap();
    assert!(tar2.index.get("note.txt").is_none() && tar2.index.get("deep.zip").is_some());
    // ... and the change is carried back into the real archive
    let before = fs::read(d.join("outer.zip")).unwrap();
    assert_eq!(ops::write_back(&ctx, &tar.path).unwrap(), [d.join("outer.zip")]);
    let reopen = |inner: &[&str]| {
        let mut a = ops::open(&ctx, &d.join("outer.zip")).unwrap();
        for i in inner {
            a = ops::open_nested(&ctx, &mut a, i).unwrap().0;
        }
        a
    };
    let t = reopen(&["photos.tar.zst"]);
    assert!(t.index.get("note.txt").is_none() && t.index.get("deep.zip").is_some(), "{:?}", t.index.entries);
    assert!(reopen(&[]).index.get("other.7z").is_some(), "the rest of the outer archive is untouched");
    // two levels deep: deep.zip inside the tar inside outer.zip
    let mut tar = reopen(&["photos.tar.zst"]);
    let (mut deep, _) = ops::open_nested(&ctx, &mut tar, "deep.zip").unwrap();
    ops::rename(&ctx, &mut deep, "a.txt", "renamed.txt").unwrap();
    assert_eq!(ops::write_back(&ctx, &deep.path).unwrap(), [tar.path.clone(), d.join("outer.zip")]);
    let deep2 = reopen(&["photos.tar.zst", "deep.zip"]);
    assert!(deep2.index.get("renamed.txt").is_some() && deep2.index.get("a.txt").is_none() && deep2.index.get("sub/b.txt").is_some(), "{:?}", deep2.index.entries);
    let mut deep2 = deep2;
    assert!(ops::test(&ctx, &mut deep2, &[]).unwrap());
    // Undo restores the real file, with a label that says where the change went
    let slot = super::undo::info().unwrap();
    assert_eq!(slot.archive, d.join("outer.zip").to_string_lossy(), "{slot:?}");
    assert!(slot.label.starts_with("Rename a.txt to renamed.txt") && slot.label.ends_with("(inside outer.zip)"), "{}", slot.label);
    super::undo::restore().unwrap();
    assert!(reopen(&["photos.tar.zst", "deep.zip"]).index.get("a.txt").is_some());
    assert_ne!(fs::read(d.join("outer.zip")).unwrap(), before, "undo goes back one change: the first write-back stays");
}

/// Previews in a compressed tar come from the heads kept while listing; the answers are the same
/// as reading the archive.
#[test]
fn tar_previews_come_from_heads_kept_while_listing() {
    let d = util::new_temp_dir("heads");
    let src = d.join("src");
    fs::create_dir_all(&src).unwrap();
    for i in 0..20 {
        fs::write(src.join(format!("f{i:02}.txt")), format!("{i}").repeat(100_000)).unwrap();
    }
    fs::write(src.join("small.txt"), "tiny").unwrap();
    let ctx = Ctx::silent(Choice::Yes);
    ops::add(&ctx, &AddSpec { archive: d.join("a.tar.zst").to_string_lossy().into(), format: "tar.zst".into(), level: 3, base_dir: src.to_string_lossy().into(), items: vec!["f05.txt".into(), "f19.txt".into(), "small.txt".into()], ..Default::default() }).unwrap();
    let mut o = ops::open(&ctx, &d.join("a.tar.zst")).unwrap();
    let take = |o: &mut ops::Opened, name: &str, limit| {
        let mut r = None;
        ops::read_entries(&Ctx::silent(Choice::No), o, &[name.to_string()], limit, &mut |_, data, size| r = Some((data, size))).unwrap();
        r.unwrap()
    };
    assert!(super::headcache::get(&o.path, "f19.txt", 10).is_some(), "kept by the listing");
    let (data, size) = take(&mut o, "f19.txt", 1000);
    assert_eq!((data, size), ("19".repeat(500).into_bytes(), 200_000));
    assert_eq!(take(&mut o, "small.txt", 1 << 20), (b"tiny".to_vec(), 4));
    // more than the head holds: read from the archive, still right
    let (data, _) = take(&mut o, "f05.txt", 80_000);
    assert_eq!(data.len(), 80_000);
    // an archive rewritten in place does not answer with old heads
    fs::write(src.join("small.txt"), "other!").unwrap();
    ops::add(&ctx, &AddSpec { archive: d.join("a.tar.zst").to_string_lossy().into(), format: "tar.zst".into(), level: 3, base_dir: src.to_string_lossy().into(), items: vec!["small.txt".into()], ..Default::default() }).unwrap();
    let mut o = ops::open(&ctx, &d.join("a.tar.zst")).unwrap();
    assert_eq!(take(&mut o, "small.txt", 100).0, b"other!");
}

/// `cargo test --release bench_tar_preview -- --ignored --nocapture`: preview the Nth file of a
/// big tar.zst, with the heads kept by the listing and straight from the archive.
#[test]
#[ignore]
fn bench_tar_preview() {
    use std::time::Instant;
    let d = util::new_temp_dir("benchtar");
    let src = d.join("src");
    fs::create_dir_all(&src).unwrap();
    let mut x = 0x9e3779b97f4a7c15u64;
    let n = 400;
    for i in 0..n {
        // word-like text that compresses about 3x
        let mut s = String::new();
        while s.len() < 1 << 20 {
            x ^= x << 13; x ^= x >> 7; x ^= x << 17;
            s.push_str(&format!("{:x} ", x % 5000));
        }
        fs::write(src.join(format!("f{i:04}.txt")), s).unwrap();
    }
    let ctx = Ctx::silent(Choice::Yes);
    let items: Vec<String> = (0..n).map(|i| format!("f{i:04}.txt")).collect();
    ops::add(&ctx, &AddSpec { archive: d.join("big.tar.zst").to_string_lossy().into(), format: "tar.zst".into(), level: 3, base_dir: src.to_string_lossy().into(), items, ..Default::default() }).unwrap();
    println!("archive: {} MB", fs::metadata(d.join("big.tar.zst")).unwrap().len() >> 20);
    let t = Instant::now();
    let mut o = ops::open(&ctx, &d.join("big.tar.zst")).unwrap();
    println!("open (list + keep heads): {:?}", t.elapsed());
    for k in [10, 200, 399] {
        let name = format!("f{k:04}.txt");
        let t = Instant::now();
        let mut got = 0;
        super::tarfmt::read_entries(&Ctx::silent(Choice::No), &o.path, std::slice::from_ref(&name), 65536, &mut |_, d, _| got = d.len()).unwrap();
        let before = t.elapsed();
        let t = Instant::now();
        ops::read_entries(&Ctx::silent(Choice::No), &mut o, &[name], 65536, &mut |_, d, _| got = d.len()).unwrap();
        println!("preview file #{k}: before {before:?}  after {:?}  ({got} bytes)", t.elapsed());
    }
}

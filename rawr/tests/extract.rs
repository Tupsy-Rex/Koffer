//! Integration tests: archives written by rawr must extract byte-identically
//! with independent implementations (7z always, unrar / bsdtar if installed).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use rawr::{Entry, Method, Writer};

fn have(tool: &str) -> bool {
    Command::new(tool)
        .arg("--help")
        .output()
        .map(|_| true)
        .unwrap_or(false)
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rawr-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// Deterministic pseudo-random bytes.
fn blob(len: usize, seed: u32) -> Vec<u8> {
    let mut s = seed.wrapping_mul(2654435761).wrapping_add(1);
    (0..len)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            s as u8
        })
        .collect()
}

/// Compressible pseudo-text with long-range repeats.
fn text(len: usize) -> Vec<u8> {
    let words: Vec<String> = (0..500u32)
        .map(|i| {
            String::from_utf8(
                blob(3 + (i % 9) as usize, i)
                    .iter()
                    .map(|b| b'a' + b % 26)
                    .collect(),
            )
            .unwrap()
        })
        .collect();
    let r = blob(len, 77);
    let mut out = Vec::with_capacity(len + 16);
    let mut i = 0;
    while out.len() < len {
        let w = &words[(r[i % r.len()] as usize * 2 + (r[(i + 1) % r.len()] as usize & 1)) % 500];
        out.extend_from_slice(w.as_bytes());
        out.push(if r[(i + 2) % r.len()] % 11 == 0 {
            b'\n'
        } else {
            b' '
        });
        i += 3;
    }
    out.truncate(len);
    out
}

/// Alternating random and repeated regions.
fn mixed(len: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut k = 0;
    while out.len() < len {
        let r = blob(1000 + k * 37 % 5000, k as u32);
        out.extend_from_slice(&r);
        for _ in 0..3 {
            out.extend_from_slice(&r[..r.len() / 2]);
        }
        k += 1;
    }
    out.truncate(len);
    out
}

fn files() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("hello.txt", b"Hello, RAR5!\n".to_vec()),
        ("empty.bin", vec![]),
        ("dir/sub/random.bin", blob(1_000_003, 1)),
        (
            "dir/ünïcödé/файл 日本語.txt",
            "Grüße, мир, 世界\n".as_bytes().to_vec(),
        ),
        ("dir/one-byte", vec![0x42]),
        ("big.bin", blob(5 * 1024 * 1024 + 17, 2)),
        ("text.txt", text(3_000_000)),
        ("zeros.bin", vec![0u8; 2_000_000]),
        ("mixed.bin", mixed(1_500_000)),
        (
            "tiny-text.txt",
            b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_vec(),
        ),
    ]
}

fn build(path: &Path, method: Method) {
    let f = fs::File::create(path).unwrap();
    let mut w = Writer::with_method(std::io::BufWriter::new(f), method).unwrap();
    let e = Entry {
        mtime: Some(1_700_000_000),
        ..Entry::default()
    };
    for d in ["dir", "dir/sub", "dir/ünïcödé", "emptydir"] {
        w.add_dir(d, &e).unwrap();
    }
    for (n, data) in files() {
        w.add_file(n, data.as_slice(), &e).unwrap();
    }
    w.finish().unwrap();
}

fn verify(out: &Path) {
    for (n, data) in files() {
        let got = fs::read(out.join(n)).unwrap_or_else(|e| panic!("{n}: {e}"));
        assert!(got == data, "content mismatch for {n}");
    }
    assert!(out.join("emptydir").is_dir());
}

fn run(cmd: &mut Command) {
    let o = cmd.output().unwrap();
    assert!(
        o.status.success(),
        "{cmd:?} failed:\n{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn sevenzip_extracts_identically() {
    if !have("7z") {
        eprintln!("skipping: 7z not installed");
        return;
    }
    let d = scratch("7z");
    let rar = d.join("t.rar");
    build(&rar, Method::Store);
    let out = d.join("out");
    run(Command::new("7z").arg("t").arg(&rar));
    run(Command::new("7z")
        .arg("x")
        .arg("-y")
        .arg(format!("-o{}", out.display()))
        .arg(&rar));
    verify(&out);
}

#[test]
fn bsdtar_extracts_identically() {
    if !have("bsdtar") {
        eprintln!("skipping: bsdtar not installed");
        return;
    }
    let d = scratch("bsdtar");
    let rar = d.join("t.rar");
    build(&rar, Method::Store);
    let out = d.join("out");
    fs::create_dir_all(&out).unwrap();
    run(Command::new("bsdtar")
        .arg("-xf")
        .arg(&rar)
        .arg("-C")
        .arg(&out));
    verify(&out);
}

#[test]
fn unrar_extracts_identically() {
    if !have("unrar") {
        eprintln!("skipping: unrar not installed");
        return;
    }
    let d = scratch("unrar");
    let rar = d.join("t.rar");
    build(&rar, Method::Store);
    let out = d.join("out");
    fs::create_dir_all(&out).unwrap();
    run(Command::new("unrar").arg("t").arg(&rar));
    run(Command::new("unrar")
        .arg("x")
        .arg("-y")
        .arg(&rar)
        .arg(format!("{}/", out.display())));
    verify(&out);
}

#[test]
fn cli_create_roundtrip() {
    if !have("7z") {
        return;
    }
    let d = scratch("cli");
    let src = d.join("src");
    fs::create_dir_all(src.join("a/b")).unwrap();
    fs::write(src.join("a/b/x.txt"), b"xyz").unwrap();
    fs::write(src.join("a/y.bin"), blob(70_000, 9)).unwrap();
    let rar = d.join("o.rar");
    run(Command::new(env!("CARGO_BIN_EXE_rawr"))
        .current_dir(&d)
        .args(["create", "o.rar", "src"]));
    let out = d.join("out");
    run(Command::new("7z")
        .arg("x")
        .arg("-y")
        .arg(format!("-o{}", out.display()))
        .arg(&rar));
    assert_eq!(fs::read(out.join("src/a/b/x.txt")).unwrap(), b"xyz");
    assert_eq!(fs::read(out.join("src/a/y.bin")).unwrap(), blob(70_000, 9));
}

#[test]
fn compressed_sevenzip_and_bsdtar() {
    let d = scratch("comp");
    let rar = d.join("t.rar");
    build(&rar, Method::Normal);
    let size = fs::metadata(&rar).unwrap().len();
    eprintln!("compressed archive: {size} bytes");
    if have("7z") {
        let out = d.join("out7");
        run(Command::new("7z").arg("t").arg(&rar));
        run(Command::new("7z")
            .arg("x")
            .arg("-y")
            .arg(format!("-o{}", out.display()))
            .arg(&rar));
        verify(&out);
    }
    if have("bsdtar") {
        let out = d.join("outbt");
        fs::create_dir_all(&out).unwrap();
        run(Command::new("bsdtar")
            .arg("-xf")
            .arg(&rar)
            .arg("-C")
            .arg(&out));
        verify(&out);
    }
    if have("unrar") {
        let out = d.join("outur");
        fs::create_dir_all(&out).unwrap();
        run(Command::new("unrar")
            .arg("x")
            .arg("-y")
            .arg(&rar)
            .arg(format!("{}/", out.display())));
        verify(&out);
    }
    let stored = d.join("s.rar");
    build(&stored, Method::Store);
    assert!(
        size < fs::metadata(&stored).unwrap().len() * 3 / 4,
        "compression should help"
    );
}

#[test]
fn metadata_extras_symlink_owner_time_comment() {
    use std::os::unix::fs::MetadataExt;
    let d = scratch("meta");
    let rar = d.join("m.rar");
    let f = fs::File::create(&rar).unwrap();
    let mut w = Writer::with_method(f, Method::Normal).unwrap();
    w.set_comment("Hello comment ü").unwrap();
    let e = Entry {
        mtime: Some(1_700_000_000),
        mtime_ns: 123_456_700,
        uid: Some(1234),
        gid: Some(4321),
        user: Some("alice".into()),
        group: Some("staff".into()),
        ..Entry::default()
    };
    w.add_file("f.txt", b"payload payload payload payload", &e)
        .unwrap();
    w.add_symlink("link", "f.txt", &Entry::default()).unwrap();
    assert!(w.set_comment("late").is_err());
    w.finish().unwrap();

    if have("7z") {
        run(Command::new("7z").arg("t").arg(&rar));
        let o = Command::new("7z")
            .arg("l")
            .arg("-slt")
            .arg(&rar)
            .output()
            .unwrap();
        let t = String::from_utf8_lossy(&o.stdout);
        assert!(t.contains("Comment = Hello comment"), "7z listing:\n{t}");
    }
    if have("bsdtar") {
        let o = Command::new("bsdtar")
            .arg("-tvf")
            .arg(&rar)
            .output()
            .unwrap();
        let t = String::from_utf8_lossy(&o.stdout);
        assert!(t.contains("link -> f.txt"), "bsdtar listing:\n{t}");
        assert!(t.contains("alice") && t.contains("staff"), "owner:\n{t}");
        let out = d.join("out");
        fs::create_dir_all(&out).unwrap();
        run(Command::new("bsdtar")
            .arg("-xf")
            .arg(&rar)
            .arg("-C")
            .arg(&out));
        let md = fs::metadata(out.join("f.txt")).unwrap();
        assert_eq!(md.mtime(), 1_700_000_000);
        assert_eq!(md.mtime_nsec(), 123_456_700);
        assert_eq!(
            fs::read_link(out.join("link")).unwrap().to_str(),
            Some("f.txt")
        );
    }
}

#[test]
fn out_of_range_times_use_filetime() {
    let d = scratch("time");
    let rar = d.join("t.rar");
    let f = fs::File::create(&rar).unwrap();
    let mut w = Writer::new(f).unwrap();
    let e = Entry {
        mtime: Some(5_000_000_000), // year 2128, > u32
        ..Entry::default()
    };
    w.add_file("far", b"x", &e).unwrap();
    w.finish().unwrap();
    if have("bsdtar") {
        let out = d.join("out");
        fs::create_dir_all(&out).unwrap();
        run(Command::new("bsdtar")
            .arg("-xf")
            .arg(&rar)
            .arg("-C")
            .arg(&out));
        use std::os::unix::fs::MetadataExt;
        assert_eq!(
            fs::metadata(out.join("far")).unwrap().mtime(),
            5_000_000_000
        );
    }
}

#[test]
fn solid_archive_roundtrip_and_smaller() {
    let d = scratch("solid");
    // Many small related files: solid should beat per-file compression.
    let base = text(40_000);
    let mut set: Vec<(String, Vec<u8>)> = Vec::new();
    for k in 0..30usize {
        let mut v = base.clone();
        for j in 0..20 {
            v[(k * 997 + j * 1999) % 40_000] = b'#';
        }
        set.push((format!("d/f{k:02}.txt"), v));
    }
    set.push(("d/empty".into(), vec![]));
    set.push(("d/late.bin".into(), blob(300_000, 5)));
    set.push(("d/late2.txt".into(), text(500_000)));

    let make = |name: &str, solid: bool| {
        let p = d.join(name);
        let f = fs::File::create(&p).unwrap();
        let mut w = Writer::with_options(
            f,
            rawr::Options {
                method: Method::Normal,
                solid,
                ..Default::default()
            },
        )
        .unwrap();
        w.add_dir("d", &Entry::default()).unwrap();
        for (n, c) in &set {
            w.add_file(n, c, &Entry::default()).unwrap();
        }
        w.finish().unwrap();
        p
    };
    let solid = make("solid.rar", true);
    let plain = make("plain.rar", false);
    let (ss, ps) = (
        fs::metadata(&solid).unwrap().len(),
        fs::metadata(&plain).unwrap().len(),
    );
    eprintln!("solid {ss} vs plain {ps}");
    assert!(ss < ps, "solid should be smaller");

    let check = |out: &Path| {
        for (n, c) in &set {
            assert!(fs::read(out.join(n)).unwrap() == *c, "mismatch {n}");
        }
    };
    if have("7z") {
        let out = d.join("o7");
        run(Command::new("7z").arg("t").arg(&solid));
        run(Command::new("7z")
            .arg("x")
            .arg("-y")
            .arg(format!("-o{}", out.display()))
            .arg(&solid));
        check(&out);
    }
    if have("bsdtar") {
        let out = d.join("obt");
        fs::create_dir_all(&out).unwrap();
        run(Command::new("bsdtar")
            .arg("-xf")
            .arg(&solid)
            .arg("-C")
            .arg(&out));
        check(&out);
    }
}

/// Fake x86 code: lots of CALL rel32 to a small set of absolute targets.
fn fake_x86(len: usize) -> Vec<u8> {
    let targets: Vec<u32> = (0..40u32).map(|i| 0x1000 + i * 0x371).collect();
    let r = blob(len, 11);
    let mut out = b"MZ".to_vec();
    out.resize(64, 0x90);
    let mut k = 0;
    while out.len() + 5 < len {
        let t = targets[r[k % r.len()] as usize % targets.len()];
        let pos = out.len() as u32;
        out.push(0xE8);
        out.extend_from_slice(&t.wrapping_sub(pos + 5).to_le_bytes());
        for _ in 0..(r[(k + 1) % r.len()] % 7) {
            out.push(0x90 + r[(k + 2) % r.len()] % 8);
        }
        k += 3;
    }
    out.resize(len, 0x90);
    out
}

fn fake_arm(len: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0u32;
    while out.len() + 4 <= len {
        if i % 3 == 0 {
            let target = 0x2000u32 + (i % 17) * 4;
            let rel = (target / 4).wrapping_sub(i) & 0x00FF_FFFF;
            out.extend_from_slice(&(rel | 0xEB00_0000).to_le_bytes());
        } else {
            out.extend_from_slice(&(0xE1A0_0000u32 + i % 5).to_le_bytes());
        }
        i += 1;
    }
    out
}

/// 16-bit stereo "audio": smooth waves.
fn fake_audio(len: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut t = 0f64;
    while out.len() + 4 <= len {
        let l = (t.sin() * 12000.0) as i16;
        let r = ((t * 1.01).cos() * 9000.0) as i16;
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&r.to_le_bytes());
        t += 0.02;
    }
    out
}

fn archive_with(path: &Path, name: &str, data: &[u8], filter: Option<rawr::Filter>) -> u64 {
    let f = fs::File::create(path).unwrap();
    let mut w = Writer::with_method(f, Method::Normal).unwrap();
    let e = Entry {
        filter,
        ..Entry::default()
    };
    w.add_file(name, data, &e).unwrap();
    w.finish().unwrap();
    fs::metadata(path).unwrap().len()
}

#[test]
fn filters_roundtrip_and_help() {
    use rawr::Filter;
    let d = scratch("filters");
    let cases: Vec<(&str, Vec<u8>, Filter)> = vec![
        ("x86.exe", fake_x86(600_000), Filter::E8),
        ("x86b.exe", fake_x86(600_000), Filter::E8E9),
        ("code.arm", fake_arm(400_000), Filter::Arm),
        ("pcm.raw", fake_audio(500_000), Filter::Delta(4)),
        ("pcm2.raw", fake_audio(500_000), Filter::Delta(2)),
        ("big-x86.exe", fake_x86(6_000_000), Filter::E8E9),
    ];
    for (name, data, filter) in cases {
        let plain = archive_with(&d.join("p.rar"), name, &data, Some(Filter::None));
        let filt = archive_with(&d.join("f.rar"), name, &data, Some(filter));
        eprintln!("{name}: plain {plain}, {filter:?} {filt}");
        assert!(
            filt < plain,
            "{name}: filter should help ({filt} vs {plain})"
        );
        for tool in ["7z", "bsdtar", "unrar"] {
            if !have(tool) {
                continue;
            }
            let out = d.join(format!("o-{tool}-{name}"));
            fs::create_dir_all(&out).unwrap();
            let rar = d.join("f.rar");
            if tool == "7z" {
                run(Command::new("7z")
                    .arg("x")
                    .arg("-y")
                    .arg(format!("-o{}", out.display()))
                    .arg(&rar));
            } else if tool == "unrar" {
                run(Command::new("unrar")
                    .arg("x")
                    .arg("-y")
                    .arg(&rar)
                    .arg(format!("{}/", out.display())));
            } else {
                run(Command::new("bsdtar")
                    .arg("-xf")
                    .arg(&rar)
                    .arg("-C")
                    .arg(&out));
            }
            assert!(fs::read(out.join(name)).unwrap() == data, "{tool} {name}");
        }
    }
}

#[test]
fn auto_detect_applies_x86_filter() {
    let d = scratch("autofilter");
    let data = fake_x86(300_000);
    let auto = archive_with(&d.join("a.rar"), "a.exe", &data, None);
    let off = archive_with(&d.join("b.rar"), "a.exe", &data, Some(rawr::Filter::None));
    assert!(auto < off);
}

#[test]
fn split_volumes_roundtrip() {
    for (label, method, solid) in [
        ("store", Method::Store, false),
        ("lz", Method::Normal, false),
        ("solid", Method::Normal, true),
    ] {
        let d = scratch(&format!("vol-{label}"));
        let files: Vec<(&str, Vec<u8>)> = vec![
            ("a/rand.bin", blob(900_000, 3)),
            ("a/text.txt", text(1_200_000)),
            ("a/empty", vec![]),
            ("a/small", b"hi".to_vec()),
            ("b.bin", blob(70_000, 4)),
        ];
        let dir = d.clone();
        let mut w = Writer::with_volumes(
            rawr::Options {
                method,
                solid,
                ..Default::default()
            },
            256 * 1024,
            move |n| {
                let f = fs::File::create(dir.join(format!("v.part{:03}.rar", n + 1)))?;
                Ok(Box::new(f) as Box<dyn std::io::Write>)
            },
        )
        .unwrap();
        w.add_dir("a", &Entry::default()).unwrap();
        for (n, c) in &files {
            w.add_file(n, c, &Entry::default()).unwrap();
        }
        let count = w.finish_volumes().unwrap();
        assert!(count > 3, "{label}: expected several volumes, got {count}");
        for n in 1..=count {
            let len = fs::metadata(d.join(format!("v.part{n:03}.rar")))
                .unwrap()
                .len();
            assert!(len <= 256 * 1024, "{label}: volume {n} is {len} bytes");
        }
        let first = d.join("v.part001.rar");
        let check = |out: &Path| {
            for (n, c) in &files {
                assert!(
                    fs::read(out.join(n)).unwrap() == *c,
                    "{label}: mismatch {n}"
                );
            }
        };
        if have("7z") {
            let out = d.join("o7");
            run(Command::new("7z")
                .arg("x")
                .arg("-y")
                .arg(format!("-o{}", out.display()))
                .arg(&first));
            check(&out);
        }
        if have("unrar") {
            let out = d.join("our");
            fs::create_dir_all(&out).unwrap();
            run(Command::new("unrar")
                .arg("x")
                .arg("-y")
                .arg(&first)
                .arg(format!("{}/", out.display())));
            check(&out);
        }
    }
}

fn encrypted_case(enc_hdr: bool) {
    let pw = "pässwörd 密码 123";
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("one.txt", text(300_000)),
        ("rand.bin", blob(100_001, 8)),
        ("exact16.bin", blob(32, 9)),
        ("empty", vec![]),
        ("tiny", b"x".to_vec()),
    ];
    for (label, method, solid, vol) in [
        ("store", Method::Store, false, None),
        ("lz", Method::Normal, false, None),
        ("solid", Method::Normal, true, None),
        ("vols", Method::Normal, false, Some(64 * 1024u64)),
    ] {
        let d = scratch(&format!("enc-{label}-{enc_hdr}"));
        let opts = rawr::Options {
            method,
            solid,
            password: Some(pw.into()),
            encrypt_headers: enc_hdr,
            ..Default::default()
        };
        let first = if let Some(size) = vol {
            let dir = d.clone();
            let mut w = Writer::with_volumes(opts, size, move |n| {
                Ok(Box::new(fs::File::create(
                    dir.join(format!("e.part{:03}.rar", n + 1)),
                )?) as Box<dyn std::io::Write>)
            })
            .unwrap();
            for (n, c) in &files {
                w.add_file(n, c, &Entry::default()).unwrap();
            }
            assert!(w.finish_volumes().unwrap() > 2);
            d.join("e.part001.rar")
        } else {
            let p = d.join("e.rar");
            let mut w = Writer::with_options(fs::File::create(&p).unwrap(), opts).unwrap();
            for (n, c) in &files {
                w.add_file(n, c, &Entry::default()).unwrap();
            }
            w.finish().unwrap();
            p
        };
        // Plaintext must not appear in the archive.
        let raw = fs::read(&first).unwrap();
        assert!(
            !raw.windows(16).any(|w| w == &files[0].1[1000..1016]),
            "{label}: plaintext leaked"
        );
        let check = |out: &Path| {
            for (n, c) in &files {
                assert!(
                    fs::read(out.join(n)).unwrap() == *c,
                    "{label}: mismatch {n}"
                );
            }
        };
        if have("7z") {
            let out = d.join("o7");
            run(Command::new("7z")
                .arg("x")
                .arg("-y")
                .arg(format!("-p{pw}"))
                .arg(format!("-o{}", out.display()))
                .arg(&first));
            check(&out);
            let bad = Command::new("7z")
                .arg("t")
                .arg("-pwrong")
                .arg(&first)
                .output()
                .unwrap();
            assert!(
                !bad.status.success(),
                "{label}: 7z accepted a wrong password"
            );
        }
        if have("unrar") {
            let out = d.join("our");
            fs::create_dir_all(&out).unwrap();
            run(Command::new("unrar")
                .arg("x")
                .arg("-y")
                .arg(format!("-p{pw}"))
                .arg(&first)
                .arg(format!("{}/", out.display())));
            check(&out);
            let bad = Command::new("unrar")
                .arg("t")
                .arg("-pwrong")
                .arg(&first)
                .output()
                .unwrap();
            assert!(
                !bad.status.success(),
                "{label}: unrar accepted a wrong password"
            );
        }
    }
}

#[test]
fn encrypted_data_roundtrip() {
    encrypted_case(false);
}

#[test]
fn encrypted_headers_roundtrip() {
    encrypted_case(true);
}

/// Noise with a skewed byte distribution and rare short repeats, like
/// FLAC/audio payloads: nearly incompressible, but the Huffman tables are
/// very skewed. Deterministic.
fn skewed_noise(seed: u64, n: usize, decay: f64, repeat_every: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut cum = Vec::with_capacity(256);
    let mut total = 0u64;
    for i in 0..256i32 {
        total += ((3000.0 * (-((i - 128).abs() as f64) / decay).exp()) as u64).max(1);
        cum.push(total);
    }
    let mut out: Vec<u8> = (0..n)
        .map(|_| {
            let r = next() % total;
            cum.partition_point(|&c| c <= r) as u8
        })
        .collect();
    for _ in 0..n / repeat_every {
        let len = 3 + (next() % 7) as usize;
        let a = (next() % (n - len) as u64) as usize;
        let b = (next() % (n - len) as u64) as usize;
        let src: Vec<u8> = out[a..a + len].to_vec();
        out[b..b + len].copy_from_slice(&src);
    }
    out
}

/// Regression: 7-Zip rejects Huffman tables that are not complete. Archives
/// of nearly incompressible data (skewed, very uneven code lengths) used to
/// contain such tables at -m3/-m5.
#[test]
fn partly_compressible_data_passes_sevenzip() {
    if !have("7z") {
        eprintln!("skipping: 7z not installed");
        return;
    }
    let d = scratch("skewed");
    let mut failures = Vec::new();
    for decay in [8.0, 10.0, 12.0] {
        for repeat_every in [300usize, 1500, 6000] {
            for seed in 1..=3u64 {
                let data = skewed_noise(seed, 600_000, decay, repeat_every);
                let name = format!("skew-{decay}-{repeat_every}-{seed}");
                for (label, method, solid, pw) in [
                    ("m1", Method::Fast, false, None),
                    ("m3", Method::Normal, false, None),
                    ("m5", Method::Best, false, None),
                    ("m3-solid", Method::Normal, true, None),
                    ("m3-enc", Method::Normal, false, Some("pw")),
                ] {
                    // Keep the run time reasonable: the extra modes on a subset.
                    if label != "m3" && (seed != 1 || repeat_every != 1500) {
                        continue;
                    }
                    let rar = d.join("t.rar");
                    let f = fs::File::create(&rar).unwrap();
                    let mut w = Writer::with_options(
                        f,
                        rawr::Options {
                            method,
                            solid,
                            password: pw.map(String::from),
                            ..Default::default()
                        },
                    )
                    .unwrap();
                    w.add_file("f.bin", &data, &Entry::default()).unwrap();
                    w.finish().unwrap();
                    let mut cmd = Command::new("7z");
                    cmd.arg("t");
                    if let Some(p) = pw {
                        cmd.arg(format!("-p{p}"));
                    }
                    let o = cmd.arg(&rar).output().unwrap();
                    if !o.status.success() {
                        failures.push(format!("{name} {label}"));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "7z rejected: {failures:?}");
}

/// Regression: in a solid archive every entry without the solid bit makes
/// 7-Zip drop its window, so every file after a directory failed. `rar` marks
/// directory entries with the solid bit; so do we now.
#[test]
fn solid_archives_with_directories_pass_sevenzip() {
    let pw = "s3cret";
    let cases: Vec<(&str, Method, Option<&str>, bool)> = vec![
        ("m1", Method::Fast, None, false),
        ("m3", Method::Normal, None, false),
        ("m5", Method::Best, None, false),
        ("m3-pw", Method::Normal, Some(pw), false),
        ("m3-hp", Method::Normal, Some(pw), true),
        ("m1-hp", Method::Fast, Some(pw), true),
    ];
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("top/a.txt", b"hello\n".to_vec()),
        ("top/sub/deep/b.txt", text(3_000)),
        ("top/sub/deep/c.txt", text(5_000)),
        ("z.bin", blob(40_000, 21)),
        ("late/f.txt", text(20_000)),
        ("late/g.txt", text(12_000)),
    ];
    for (label, method, password, hp) in cases {
        let d = scratch(&format!("soliddirs-{label}"));
        let rar = d.join("t.rar");
        let mut w = Writer::with_options(
            fs::File::create(&rar).unwrap(),
            rawr::Options {
                method,
                solid: true,
                password: password.map(String::from),
                encrypt_headers: hp,
                ..Default::default()
            },
        )
        .unwrap();
        let e = Entry::default();
        w.add_dir("top", &e).unwrap(); // directory before any data
        w.add_file(files[0].0, &files[0].1, &e).unwrap();
        w.add_dir("top/sub", &e).unwrap(); // directory between files
        w.add_dir("top/sub/deep", &e).unwrap(); // nested
        w.add_file(files[1].0, &files[1].1, &e).unwrap();
        w.add_file(files[2].0, &files[2].1, &e).unwrap();
        w.add_dir("empty1", &e).unwrap(); // empty directories
        w.add_dir("empty1/empty2", &e).unwrap();
        w.add_symlink("top/link", "a.txt", &e).unwrap();
        w.add_file(files[3].0, &files[3].1, &e).unwrap();
        w.add_dir("late", &e).unwrap();
        w.add_file(files[4].0, &files[4].1, &e).unwrap();
        w.add_file(files[5].0, &files[5].1, &e).unwrap();
        w.finish().unwrap();

        let check = |out: &Path| {
            for (n, c) in &files {
                assert!(
                    fs::read(out.join(n)).unwrap() == *c,
                    "{label}: mismatch {n}"
                );
            }
            assert!(out.join("empty1/empty2").is_dir(), "{label}: empty dir");
        };
        let pflag = password
            .map(|p| format!("-p{p}"))
            .unwrap_or_else(|| "-p-".into());
        if have("7z") {
            run(Command::new("7z").arg("t").arg(&pflag).arg(&rar));
            let out = d.join("o7");
            run(Command::new("7z")
                .arg("x")
                .arg("-y")
                .arg(&pflag)
                .arg(format!("-o{}", out.display()))
                .arg(&rar));
            check(&out);
        }
        if have("unrar") {
            let out = d.join("our");
            fs::create_dir_all(&out).unwrap();
            run(Command::new("unrar")
                .arg("x")
                .arg("-y")
                .arg(&pflag)
                .arg(&rar)
                .arg(format!("{}/", out.display())));
            check(&out);
        }
        if have("bsdtar") && password.is_none() {
            let out = d.join("obt");
            fs::create_dir_all(&out).unwrap();
            run(Command::new("bsdtar")
                .arg("-xf")
                .arg(&rar)
                .arg("-C")
                .arg(&out));
            check(&out);
        }
    }
}

/// Incompressible data is emitted without match search; compressible stretches
/// inside it must still be found, and every mode must stay valid.
#[test]
fn incompressible_skip_keeps_archives_valid_and_finds_compressible_parts() {
    // [noise 2 MB][text 1 MB][noise 2 MB][text 1 MB][noise 1 MB]
    let mut data = Vec::new();
    data.extend(blob(2_000_000, 31));
    data.extend(text(1_000_000));
    data.extend(blob(2_000_000, 32));
    data.extend(text(1_000_000));
    data.extend(blob(1_000_000, 33));
    let noise = 5_000_000usize;
    let d = scratch("skipmix");
    for (label, method) in [
        ("m1", Method::Fast),
        ("m3", Method::Normal),
        ("m5", Method::Best),
    ] {
        let rar = d.join(format!("{label}.rar"));
        let progress = rawr::Progress::new();
        let mut w = Writer::with_options(
            fs::File::create(&rar).unwrap(),
            rawr::Options {
                method,
                progress: Some(progress.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        w.add_file("mix.bin", &data, &Entry::default()).unwrap();
        w.finish().unwrap();
        let size = fs::metadata(&rar).unwrap().len() as usize;
        // The 2 MB of text must have shrunk a lot (text compresses ~5x here).
        assert!(
            size < noise + 700_000,
            "{label}: compressible parts were not compressed ({size} bytes)"
        );
        assert_eq!(
            progress.done.load(std::sync::atomic::Ordering::Relaxed),
            data.len() as u64,
            "{label}: done counter"
        );
        if have("7z") {
            let out = d.join(format!("o7-{label}"));
            run(Command::new("7z")
                .arg("x")
                .arg("-y")
                .arg(format!("-o{}", out.display()))
                .arg(&rar));
            assert!(
                fs::read(out.join("mix.bin")).unwrap() == data,
                "{label}: 7z"
            );
        }
        if have("bsdtar") {
            let out = d.join(format!("obt-{label}"));
            fs::create_dir_all(&out).unwrap();
            run(Command::new("bsdtar")
                .arg("-xf")
                .arg(&rar)
                .arg("-C")
                .arg(&out));
            assert!(
                fs::read(out.join("mix.bin")).unwrap() == data,
                "{label}: bsdtar"
            );
        }
    }
}

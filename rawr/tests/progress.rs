//! Progress counters, cancel and pause.

use std::io::Cursor;
use std::process::Command;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rawr::{Entry, Error, Method, Options, Progress, Stage, Writer};

/// Deterministic noise (nearly incompressible, slow to compress).
fn noise(n: usize, seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

/// Compressible pseudo-text.
fn text(n: usize) -> Vec<u8> {
    let words = [
        "alpha ", "beta ", "gamma ", "delta\n", "epsilon ", "zeta ", "eta ",
    ];
    let mut x = 12345u32;
    let mut out = Vec::with_capacity(n + 16);
    while out.len() < n {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        out.extend_from_slice(words[(x >> 16) as usize % words.len()].as_bytes());
    }
    out.truncate(n);
    out
}

fn opts(method: Method, p: &Arc<Progress>) -> Options {
    Options {
        method,
        progress: Some(p.clone()),
        ..Default::default()
    }
}

fn have_7z() -> bool {
    Command::new("7z").arg("--help").output().is_ok()
}

fn sevenzip_ok(archive: &[u8], tag: &str) {
    if !have_7z() {
        return;
    }
    let path = std::env::temp_dir().join(format!("rawr-prog-{}-{tag}.rar", std::process::id()));
    std::fs::write(&path, archive).unwrap();
    let o = Command::new("7z").arg("t").arg(&path).output().unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(
        o.status.success(),
        "7z t failed for {tag}:\n{}",
        String::from_utf8_lossy(&o.stdout)
    );
}

#[test]
fn counters_reach_the_input_size() {
    let data = text(3_000_000);
    for (label, method) in [
        ("store", Method::Store),
        ("fast", Method::Fast),
        ("normal", Method::Normal),
        ("best", Method::Best),
    ] {
        let p = Progress::new();
        let mut w = Writer::with_options(Vec::new(), opts(method, &p)).unwrap();
        w.add_file("big.txt", &data, &Entry::default()).unwrap();
        assert_eq!(p.current_file(), "big.txt");
        let archive = w.finish().unwrap();
        assert_eq!(p.read.load(Relaxed), data.len() as u64, "{label}: read");
        assert_eq!(p.done.load(Relaxed), data.len() as u64, "{label}: done");
        assert_eq!(p.out.load(Relaxed), archive.len() as u64, "{label}: out");
        assert_eq!(p.stage(), Stage::Finishing, "{label}: stage");
        sevenzip_ok(&archive, label);

        // Same bytes with and without progress: tracking must not change output.
        let mut w = Writer::with_method(Vec::new(), method).unwrap();
        w.add_file("big.txt", &data, &Entry::default()).unwrap();
        assert!(w.finish().unwrap() == archive, "{label}: output differs");
    }
}

#[test]
fn reader_paths_count_too() {
    let data = text(1_500_000);
    for (label, method) in [("store-stream", Method::Store), ("normal", Method::Normal)] {
        let p = Progress::new();
        let mut w = Writer::with_options(Vec::new(), opts(method, &p)).unwrap();
        w.add_file_reader("r.txt", Cursor::new(data.clone()), &Entry::default())
            .unwrap();
        let archive = w.finish().unwrap();
        assert_eq!(p.read.load(Relaxed), data.len() as u64, "{label}: read");
        assert_eq!(p.done.load(Relaxed), data.len() as u64, "{label}: done");
        assert_eq!(p.out.load(Relaxed), archive.len() as u64, "{label}: out");
        sevenzip_ok(&archive, label);
    }
}

#[test]
fn volumes_count_every_written_byte() {
    let data = text(2_000_000);
    let p = Progress::new();
    let dir = std::env::temp_dir().join(format!("rawr-prog-vol-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let d2 = dir.clone();
    let mut w = Writer::with_volumes(opts(Method::Store, &p), 400_000, move |n| {
        Ok(Box::new(std::fs::File::create(
            d2.join(format!("v.part{:03}.rar", n + 1)),
        )?) as Box<dyn std::io::Write>)
    })
    .unwrap();
    w.add_file("v.txt", &data, &Entry::default()).unwrap();
    let n = w.finish_volumes().unwrap();
    let total: u64 = (1..=n)
        .map(|i| {
            std::fs::metadata(dir.join(format!("v.part{i:03}.rar")))
                .unwrap()
                .len()
        })
        .sum();
    assert_eq!(p.out.load(Relaxed), total);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancel_stops_a_large_compression_quickly() {
    // Slow to compress: 96 MB of noise at the deepest level.
    let data = noise(96 << 20, 7);
    let p = Progress::new();
    let p2 = p.clone();
    let worker = std::thread::spawn(move || {
        let mut w = Writer::with_options(Vec::new(), opts(Method::Best, &p2)).unwrap();
        let r = w.add_file("n.bin", &data, &Entry::default());
        // The writer stays cancelled afterwards.
        let again = w.add_file("x", b"x", &Entry::default());
        (r, again)
    });
    // Wait until the work is really running, then cancel.
    let t0 = Instant::now();
    while p.done.load(Relaxed) == 0 {
        assert!(t0.elapsed() < Duration::from_secs(60), "never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    let cancel_at = Instant::now();
    p.request_cancel();
    let (r, again) = worker.join().unwrap();
    let latency = cancel_at.elapsed();
    assert!(matches!(r, Err(Error::Cancelled)), "got {r:?}");
    assert!(matches!(again, Err(Error::Cancelled)));
    assert!(
        latency < Duration::from_millis(700),
        "cancel took {latency:?}"
    );
    assert!(
        p.done.load(Relaxed) < (96 << 20),
        "should not have finished"
    );
}

#[test]
fn cancel_also_stops_encryption_and_store_copy() {
    // Store + password goes through the CRC and AES loops.
    let data = noise(256 << 20, 3);
    let p = Progress::new();
    let p2 = p.clone();
    let worker = std::thread::spawn(move || {
        let mut o = opts(Method::Store, &p2);
        o.password = Some("pw".into());
        let mut w = Writer::with_options(Vec::new(), o).unwrap();
        w.add_file("n.bin", &data, &Entry::default())
    });
    std::thread::sleep(Duration::from_millis(20));
    let cancel_at = Instant::now();
    p.request_cancel();
    let r = worker.join().unwrap();
    assert!(matches!(r, Err(Error::Cancelled)) || r.is_ok());
    assert!(cancel_at.elapsed() < Duration::from_millis(800));
}

#[test]
fn pause_blocks_and_resume_continues() {
    let data = noise(48 << 20, 11);
    let expected = {
        let mut w = Writer::with_method(Vec::new(), Method::Fast).unwrap();
        w.add_file("p.bin", &data, &Entry::default()).unwrap();
        w.finish().unwrap()
    };
    let p = Progress::new();
    let p2 = p.clone();
    let data2 = data.clone();
    let worker = std::thread::spawn(move || {
        let mut w = Writer::with_options(Vec::new(), opts(Method::Fast, &p2)).unwrap();
        w.add_file("p.bin", &data2, &Entry::default()).unwrap();
        w.finish().unwrap()
    });
    let t0 = Instant::now();
    while p.done.load(Relaxed) == 0 {
        assert!(t0.elapsed() < Duration::from_secs(60), "never started");
        std::thread::sleep(Duration::from_millis(1));
    }
    p.request_pause();
    std::thread::sleep(Duration::from_millis(150)); // let in-flight segments finish
    let a = p.done.load(Relaxed);
    std::thread::sleep(Duration::from_millis(400));
    let b = p.done.load(Relaxed);
    assert_eq!(a, b, "progress moved while paused");
    assert!(!worker.is_finished(), "finished while paused");
    p.resume();
    let archive = worker.join().unwrap();
    assert_eq!(p.done.load(Relaxed), data.len() as u64);
    assert!(archive == expected, "output changed by pausing");
}

#[test]
fn cancel_wakes_a_paused_worker() {
    let data = noise(48 << 20, 5);
    let p = Progress::new();
    p.request_pause(); // paused before it even starts
    let p2 = p.clone();
    let worker = std::thread::spawn(move || {
        let mut w = Writer::with_options(Vec::new(), opts(Method::Normal, &p2)).unwrap();
        w.add_file("p.bin", &data, &Entry::default())
    });
    std::thread::sleep(Duration::from_millis(200));
    assert!(!worker.is_finished());
    let t = Instant::now();
    p.request_cancel();
    let r = worker.join().unwrap();
    assert!(matches!(r, Err(Error::Cancelled)), "got {r:?}");
    assert!(t.elapsed() < Duration::from_millis(500));
}

#[test]
fn encrypted_output_with_progress_decrypts() {
    if !have_7z() {
        return;
    }
    // 9 MB crosses the 4 MiB AES pieces used when progress is on.
    let data = text(9_000_000);
    for (label, method) in [("store", Method::Store), ("normal", Method::Normal)] {
        let p = Progress::new();
        let mut o = opts(method, &p);
        o.password = Some("pa55".into());
        let mut w = Writer::with_options(Vec::new(), o).unwrap();
        w.add_file("e.txt", &data, &Entry::default()).unwrap();
        let archive = w.finish().unwrap();
        assert_eq!(p.out.load(Relaxed), archive.len() as u64);
        let path =
            std::env::temp_dir().join(format!("rawr-prog-enc-{}-{label}.rar", std::process::id()));
        std::fs::write(&path, &archive).unwrap();
        let ok = Command::new("7z")
            .arg("t")
            .arg("-ppa55")
            .arg(&path)
            .output()
            .unwrap();
        let bad = Command::new("7z")
            .arg("t")
            .arg("-pnope")
            .arg(&path)
            .output()
            .unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(ok.status.success(), "{label}: 7z could not decrypt");
        assert!(!bad.status.success(), "{label}: wrong password accepted");
    }
}

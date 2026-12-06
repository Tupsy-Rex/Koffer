//! Scriptable command line: `koffer a|x|l|t|d ...` runs the archive core without starting the GUI.
//! Progress goes to stderr (only on a terminal), results to stdout.
//! Exit codes: 0 success, 1 problems found (test), 2 failure, 3 cancelled / password missing.

use crate::core::job::{Choice, Ctx, Meter, OpError};
use crate::core::ops::{self, AddSpec, ExtractOpts};
use crate::core::util;
use serde_json::json;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const COMMANDS: [&str; 5] = ["a", "x", "l", "t", "d"];

pub const HELP: &str = "Command line mode (no window):
  koffer a [-m0..5] [-p PASS] [-v SIZE] [-x MASK]... [--delete] ARCHIVE FILES...
                                   Add files (format from the extension: .7z .zip .tar[.gz|.bz2|.xz|.zst] .sh)
  koffer x [-p PASS] [-y | -n | -r] ARCHIVE [DEST]
                                   Extract with full paths (default DEST: current folder).
                                   -y overwrite, -n skip existing (default), -r rename new files
  koffer l [-p PASS] [--json] ARCHIVE  List contents
  koffer t [-p PASS] ARCHIVE           Test integrity (exit 1 if problems are found)
  koffer d [-p PASS] ARCHIVE PATHS...  Delete entries from an archive
  Options: -q quiet (no progress). Exit codes: 0 ok, 1 problems found, 2 failure, 3 cancelled.
";

struct Opts {
    password: Option<String>,
    level: usize,
    volume: String,
    excludes: Vec<String>,
    delete_after: bool,
    overwrite: u8,
    json: bool,
    quiet: bool,
    rest: Vec<String>,
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { password: None, level: 3, volume: String::new(), excludes: vec![], delete_after: false, overwrite: 2, json: false, quiet: false, rest: vec![] };
    let mut it = args.iter();
    let mut only_files = false;
    while let Some(a) = it.next() {
        if only_files || !a.starts_with('-') || a == "-" {
            o.rest.push(a.clone());
            continue;
        }
        let mut value = |name: &str| it.next().cloned().ok_or_else(|| format!("{name} needs a value"));
        match a.as_str() {
            "--" => only_files = true,
            "-p" => o.password = Some(value("-p")?),
            "-v" => o.volume = value("-v")?,
            "-x" => o.excludes.push(value("-x")?),
            "--delete" => o.delete_after = true,
            "--json" => o.json = true,
            "-q" => o.quiet = true,
            "-y" => o.overwrite = 1,
            "-n" => o.overwrite = 2,
            "-r" => o.overwrite = 3,
            m if m.len() == 3 && m.starts_with("-m") && m.as_bytes()[2].is_ascii_digit() => {
                o.level = (m.as_bytes()[2] - b'0').min(5) as usize;
            }
            p if p.starts_with("-p") && p.len() > 2 => o.password = Some(p[2..].to_string()),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(o)
}

/// Reads a password from the terminal with echo turned off.
fn read_password_tty(prompt: &str) -> Option<String> {
    let mut tty = std::fs::OpenOptions::new().read(true).write(true).open("/dev/tty").ok()?;
    use std::os::fd::AsRawFd;
    let fd = tty.as_raw_fd();
    // SAFETY: termios is plain data; we restore the previous settings before returning.
    let mut old: libc::termios = unsafe { std::mem::zeroed() };
    let have_termios = unsafe { libc::tcgetattr(fd, &mut old) } == 0;
    if have_termios {
        let mut quiet = old;
        quiet.c_lflag &= !libc::ECHO;
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, &quiet) };
    }
    let _ = write!(tty, "{prompt}");
    let _ = tty.flush();
    let mut line = String::new();
    let ok = std::io::BufRead::read_line(&mut std::io::BufReader::new(&mut tty), &mut line).is_ok();
    if have_termios {
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, &old) };
    }
    let _ = writeln!(tty);
    ok.then(|| line.trim_end_matches(['\n', '\r']).to_string()).filter(|s| !s.is_empty())
}

fn make_ctx(o: &Opts) -> Ctx {
    let show = !o.quiet && std::io::stderr().is_terminal();
    let meter = Arc::new(Meter::default());
    let m = meter.clone();
    let given = Mutex::new(o.password.clone());
    let interactive = std::io::stdin().is_terminal();
    Ctx::new(
        Box::new(move |pct, file| {
            if show {
                let name: String = file.chars().rev().take(60).collect::<Vec<_>>().into_iter().rev().collect();
                let speed = m.rate().map(|r| format!(" {:>11}", format!("{}/s", util::human(r.bytes_per_sec as u64)))).unwrap_or_default();
                eprint!("\r\x1b[K{pct:3}%{speed} {name}");
            }
        }),
        Box::new(move |archive, wrong| {
            // a password given with -p is used once; after that only the terminal can help
            if let Some(p) = given.lock().ok().and_then(|mut g| g.take()) {
                return Some(p);
            }
            if wrong {
                eprintln!("\rWrong password for {archive}");
            }
            if interactive {
                read_password_tty(&format!("Password for {archive}: "))
            } else {
                None
            }
        }),
        Box::new(|_| (Choice::No, None)),
    )
    .with_meter(meter)
}

fn fail(e: OpError) -> i32 {
    match e {
        OpError::Cancelled => {
            eprintln!("\rCancelled (or a password is needed: use -p)");
            3
        }
        e => {
            eprintln!("\rError: {e}");
            2
        }
    }
}

fn abs(p: &str) -> PathBuf {
    let pb = PathBuf::from(p);
    if pb.is_absolute() {
        pb
    } else {
        std::env::current_dir().unwrap_or_default().join(pb)
    }
}

fn done(o: &Opts) {
    if !o.quiet && std::io::stderr().is_terminal() {
        eprint!("\r\x1b[K");
    }
}

/// Runs a command-line request; `args` excludes the program name. Returns the exit code.
pub fn run(args: &[String], out: &mut dyn Write) -> i32 {
    let Some((cmd, rest)) = args.split_first() else {
        let _ = write!(out, "{HELP}");
        return 2;
    };
    let o = match parse(rest) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("koffer: {e}\n\n{HELP}");
            return 2;
        }
    };
    let Some(archive) = o.rest.first().map(|a| abs(a)) else {
        eprintln!("koffer: missing ARCHIVE\n\n{HELP}");
        return 2;
    };
    if cmd != "a" && !ops::first_volume(&archive).exists() {
        eprintln!("koffer: no such file: {}", archive.display());
        return 2;
    }
    let ctx = make_ctx(&o);
    let code = match cmd.as_str() {
        "a" => {
            let files: Vec<PathBuf> = o.rest[1..].iter().map(|f| abs(f)).collect();
            if files.is_empty() {
                eprintln!("koffer: nothing to add");
                return 2;
            }
            let Some(format) = ops::formats().into_iter().filter(|f| f.available).find(|f| archive.to_string_lossy().to_lowercase().ends_with(f.ext)).map(|f| f.id) else {
                eprintln!("koffer: cannot tell the format from {} (use .7z, .zip, .tar.gz, ...)", archive.display());
                return 2;
            };
            // group by parent folder so each file keeps a short path inside the archive
            let base = files[0].parent().map(Path::to_path_buf).unwrap_or_default();
            let items: Vec<String> = files.iter().map(|f| f.strip_prefix(&base).map(|r| r.to_string_lossy().to_string()).unwrap_or_else(|_| f.to_string_lossy().to_string())).collect();
            let spec = AddSpec {
                archive: archive.to_string_lossy().to_string(),
                format: format.to_string(),
                level: o.level,
                password: o.password.clone().unwrap_or_default(),
                encrypt_names: o.password.is_some(),
                volume: o.volume.clone(),
                excludes: o.excludes.join(";"),
                delete_after: o.delete_after,
                base_dir: base.to_string_lossy().to_string(),
                items,
                store_compressed: true,
                ..Default::default()
            };
            match ops::add(&ctx, &spec) {
                Ok(()) => {
                    done(&o);
                    let _ = writeln!(out, "Created {}", archive.display());
                    0
                }
                Err(e) => fail(e),
            }
        }
        "x" => {
            let dest = o.rest.get(1).map(|d| abs(d)).unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
            let opts = ExtractOpts { dest: dest.to_string_lossy().to_string(), update: 0, overwrite: o.overwrite, paths: 1, keep_broken: false, safety: false };
            match ops::open(&ctx, &ops::first_volume(&archive)).and_then(|mut a| ops::extract(&ctx, &mut a, &[], "", &opts)) {
                Ok(()) => {
                    done(&o);
                    let _ = writeln!(out, "Extracted to {}", dest.display());
                    0
                }
                Err(e) => fail(e),
            }
        }
        "l" => match ops::open(&ctx, &ops::first_volume(&archive)) {
            Ok(a) => {
                let mut entries: Vec<_> = a.index.entries.iter().filter(|e| !e.synthetic).collect();
                entries.sort_by(|x, y| x.path.cmp(&y.path));
                if o.json {
                    let list: Vec<_> = entries
                        .iter()
                        .map(|e| json!({"path": e.path, "dir": e.is_dir, "size": e.size, "packed": e.packed, "modified": e.mtime, "crc32": e.crc, "encrypted": e.encrypted}))
                        .collect();
                    let _ = writeln!(out, "{}", json!({"archive": archive, "type": a.props.kind, "entries": list}));
                } else {
                    for e in &entries {
                        let _ = writeln!(out, "{:>14}  {:16}  {}{}", if e.is_dir { "<DIR>".to_string() } else { util::group(e.size) }, util::fmt_time(e.mtime), e.path, if e.encrypted { "*" } else { "" });
                    }
                    let (dirs, files) = a.index.counts();
                    let _ = writeln!(out, "{} files, {} folders, {} bytes", util::group(files as u64), util::group(dirs as u64), util::group(a.index.total_size()));
                }
                0
            }
            Err(e) => fail(e),
        },
        "t" => match ops::open(&ctx, &ops::first_volume(&archive)).and_then(|mut a| ops::test(&ctx, &mut a, &[])) {
            Ok(true) => {
                done(&o);
                let _ = writeln!(out, "No errors found in {}", archive.display());
                0
            }
            Ok(false) => {
                done(&o);
                for m in ctx.messages() {
                    let _ = writeln!(out, "{m}");
                }
                let _ = writeln!(out, "Errors were found in {}", archive.display());
                1
            }
            Err(e) => fail(e),
        },
        "d" => {
            let paths: Vec<String> = o.rest[1..].to_vec();
            if paths.is_empty() {
                eprintln!("koffer: nothing to delete");
                return 2;
            }
            match ops::open(&ctx, &archive).and_then(|mut a| ops::delete(&ctx, &mut a, &paths)) {
                Ok(()) => {
                    done(&o);
                    let _ = writeln!(out, "Deleted {} entr{} from {}", paths.len(), if paths.len() == 1 { "y" } else { "ies" }, archive.display());
                    0
                }
                Err(e) => fail(e),
            }
        }
        other => {
            eprintln!("koffer: unknown command {other}\n\n{HELP}");
            2
        }
    };
    let _ = out.flush();
    crate::core::log::record("cli", cmd, &archive.to_string_lossy(), code == 0, match code {
        0 => "",
        1 => "problems found",
        3 => "cancelled",
        _ => "failed",
    }, &ctx.messages());
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn run_ok(args: &[&str]) -> (i32, String) {
        let mut out = Vec::new();
        let code = run(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &mut out);
        (code, String::from_utf8_lossy(&out).to_string())
    }

    #[test]
    fn add_list_test_extract_delete() {
        let d = util::new_temp_dir("cli");
        fs::create_dir_all(d.join("src/docs")).unwrap();
        fs::write(d.join("src/docs/a.txt"), "alpha").unwrap();
        fs::write(d.join("src/docs/b.log"), "bravo").unwrap();
        let arc = d.join("c.7z");
        let (a, s) = (arc.to_string_lossy().to_string(), d.join("src/docs").to_string_lossy().to_string());
        let (code, out) = run_ok(&["a", "-q", "-m5", "-x", "*.log", &a, &s]);
        assert_eq!(code, 0, "{out}");
        let (code, out) = run_ok(&["l", "--json", &a]);
        assert_eq!(code, 0);
        let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
        let paths: Vec<&str> = v["entries"].as_array().unwrap().iter().map(|e| e["path"].as_str().unwrap()).collect();
        assert!(paths.contains(&"docs/a.txt") && !paths.contains(&"docs/b.log"), "{paths:?}");
        assert_eq!(run_ok(&["t", "-q", &a]).0, 0);
        let dest = d.join("out").to_string_lossy().to_string();
        assert_eq!(run_ok(&["x", "-q", &a, &dest]).0, 0);
        assert_eq!(fs::read_to_string(d.join("out/docs/a.txt")).unwrap(), "alpha");
        // -n (default) keeps an existing file, -y overwrites it
        fs::write(d.join("out/docs/a.txt"), "mine").unwrap();
        run_ok(&["x", "-q", &a, &dest]);
        assert_eq!(fs::read_to_string(d.join("out/docs/a.txt")).unwrap(), "mine");
        run_ok(&["x", "-q", "-y", &a, &dest]);
        assert_eq!(fs::read_to_string(d.join("out/docs/a.txt")).unwrap(), "alpha");
        assert_eq!(run_ok(&["d", "-q", &a, "docs/a.txt"]).0, 0);
        let (_, out) = run_ok(&["l", "--json", &a]);
        assert!(!out.contains("docs/a.txt"));
        // errors
        assert_eq!(run_ok(&["l", &d.join("missing.7z").to_string_lossy()]).0, 2);
        assert_eq!(run_ok(&["a", &d.join("x.unknown").to_string_lossy(), &s]).0, 2);
        assert_eq!(run_ok(&["z", &a]).0, 2);
    }

    #[test]
    fn password_from_option() {
        let d = util::new_temp_dir("cli-pw");
        fs::create_dir_all(d.join("src")).unwrap();
        fs::write(d.join("src/s.txt"), "secret").unwrap();
        let a = d.join("p.7z").to_string_lossy().to_string();
        let s = d.join("src/s.txt").to_string_lossy().to_string();
        assert_eq!(run_ok(&["a", "-q", "-p", "hunter2", &a, &s]).0, 0);
        // header encryption: listing without the password cannot succeed (no terminal in tests)
        assert_eq!(run_ok(&["l", &a]).0, 3);
        let (code, out) = run_ok(&["l", "-phunter2", &a]);
        assert!(code == 0 && out.contains("s.txt"), "{out}");
    }
}

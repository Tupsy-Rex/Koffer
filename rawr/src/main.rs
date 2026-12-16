use std::fs::{self, File};
use std::io::BufWriter;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::ExitCode;

use rawr::{Entry, Method, Options, Writer};

const USAGE: &str = "rawr - clean-room RAR5 writer (stage 1: store only)

USAGE:
    rawr create [-m0|-m1|-m3|-m5] [-s] [-v<size>] [-p<password>] <out.rar> <file-or-dir>...

    -m0   store only
    -m1   fastest compression
    -m3   LZ+Huffman compression (default)
    -m5   deeper search: smaller, slower
    -p<password>  encrypt file data (AES-256); or set RAWR_PASSWORD
    -hp<password>  like -p, and also encrypt file names and headers
    -s    solid archive (shared compression window)
    -v<size>  split into volumes of <size> bytes (k/m/g suffix), out.part001.rar, ...

Directories are added recursively. Entry names are the given paths with any
leading '/' and '..' components rejected; use relative paths.";

fn add_path<W: std::io::Write>(w: &mut Writer<W>, path: &Path, name: &str) -> Result<(), String> {
    let md = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let entry = Entry {
        mtime: Some(md.mtime()),
        mode: Some(md.mode()),
        mtime_ns: md.mtime_nsec() as u32,
        uid: Some(md.uid() as u64),
        gid: Some(md.gid() as u64),
        ..Entry::default()
    };
    let err = |e: rawr::Error| format!("{}: {e}", path.display());
    if md.file_type().is_symlink() {
        let target = fs::read_link(path).map_err(|e| format!("{}: {e}", path.display()))?;
        w.add_symlink(name, &target.to_string_lossy(), &entry)
            .map_err(err)?;
    } else if md.is_dir() {
        w.add_dir(name, &entry).map_err(err)?;
        let mut kids: Vec<_> = fs::read_dir(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .collect::<Result<_, _>>()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        kids.sort_by_key(|k| k.file_name());
        for k in kids {
            let child = format!("{name}/{}", k.file_name().to_string_lossy());
            add_path(w, &k.path(), &child)?;
        }
    } else if md.is_file() {
        let f = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        w.add_file_reader(name, f, &entry).map_err(err)?;
    } else {
        eprintln!(
            "rawr: skipping {} (not a regular file or directory)",
            path.display()
        );
    }
    Ok(())
}

fn parse_size(s: &str) -> Option<u64> {
    let (num, mult) = match s.chars().last()? {
        'k' | 'K' => (&s[..s.len() - 1], 1u64 << 10),
        'm' | 'M' => (&s[..s.len() - 1], 1 << 20),
        'g' | 'G' => (&s[..s.len() - 1], 1 << 30),
        _ => (s, 1),
    };
    num.parse::<u64>().ok()?.checked_mul(mult)
}

fn volume_name(out: &str, n: u32) -> String {
    let base = out.strip_suffix(".rar").unwrap_or(out);
    format!("{base}.part{:03}.rar", n + 1)
}

fn create(out: &str, opts: Options, volume: Option<u64>, inputs: &[String]) -> Result<(), String> {
    if let Some(size) = volume {
        let base = out.to_owned();
        let mut w = Writer::with_volumes(opts, size, move |n| {
            let f = File::create(volume_name(&base, n))?;
            Ok(Box::new(BufWriter::new(f)) as Box<dyn std::io::Write>)
        })
        .map_err(|e| e.to_string())?;
        for p in inputs {
            add_path(&mut w, Path::new(p), p.trim_end_matches('/'))?;
        }
        w.finish_volumes().map_err(|e| e.to_string())?;
        return Ok(());
    }
    let f = File::create(out).map_err(|e| format!("{out}: {e}"))?;
    let mut w = Writer::with_options(BufWriter::new(f), opts).map_err(|e| e.to_string())?;
    for p in inputs {
        let name = p.trim_end_matches('/');
        add_path(&mut w, Path::new(p), name)?;
    }
    w.finish().map_err(|e| e.to_string())?;
    Ok(())
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("create") {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    args.remove(0);
    let mut method = Method::Normal;
    let mut solid = false;
    let mut volume = None;
    let mut encrypt_headers = false;
    let mut password = std::env::var("RAWR_PASSWORD").ok();
    while let Some(flag) = args.first().filter(|a| a.starts_with('-')) {
        method = match flag.as_str() {
            "-m0" => Method::Store,
            "-m1" => Method::Fast,
            "-m3" => Method::Normal,
            "-m5" => Method::Best,
            p if p.starts_with("-hp") => {
                password = Some(p[3..].to_owned());
                encrypt_headers = true;
                args.remove(0);
                continue;
            }
            p if p.starts_with("-p") => {
                password = Some(p[2..].to_owned());
                args.remove(0);
                continue;
            }
            v if v.starts_with("-v") => {
                volume = parse_size(&v[2..]);
                if volume.is_none() {
                    eprintln!("rawr: bad volume size {v}");
                    return ExitCode::from(2);
                }
                args.remove(0);
                continue;
            }
            "-s" => {
                solid = true;
                args.remove(0);
                continue;
            }
            _ => {
                eprintln!("rawr: unsupported method {flag}\n{USAGE}");
                return ExitCode::from(2);
            }
        };
        args.remove(0);
    }
    if args.len() < 2 {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    match create(
        &args[0],
        Options {
            method,
            solid,
            password,
            encrypt_headers,
            progress: None,
        },
        volume,
        &args[1..],
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rawr: {e}");
            let _ = fs::remove_file(&args[0]);
            ExitCode::FAILURE
        }
    }
}

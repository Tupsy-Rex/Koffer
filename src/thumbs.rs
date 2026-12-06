//! Image thumbnails for the Icons view, made in the background and cached.
//!
//! Files on disk use the shared freedesktop cache (~/.cache/thumbnails/normal), so thumbnails that
//! Dolphin already made (videos and documents too) show up at once, and ours help Dolphin.
//! Entries inside archives are read in one batch (one pass over a tar, direct seeks in a ZIP, see
//! `ops::read_entries`) and cached in ~/.cache/koffer/thumbnails under a key made of the archive's
//! path, size and time and the entry's path; archives held in memory get session-only thumbnails.

use crate::core::job::{Choice, Ctx};
use crate::core::ops::{self, Opened};
use crate::core::{memarc, util};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Thumbnail size in pixels: the spec's "normal" size.
pub const SIZE: u32 = 128;
/// Images larger than this are not read for a thumbnail.
const MAX_IMAGE: u64 = 64 * 1024 * 1024;

// the formats the image decoders built in here read
const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "jpe", "jfif", "gif", "bmp", "webp", "tif", "tiff", "ico", "tga", "ppm", "pgm", "pbm", "pnm"];

pub fn is_image(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| IMAGE_EXT.contains(&e.to_ascii_lowercase().as_str()))
}

fn cache_home() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache"))
}

/// Reads an image from `data` (or, when empty, the file `source`), scales it to fit size x size
/// (EXIF rotation applied) and writes a PNG to `out` with the spec's Thumb::URI / Thumb::MTime
/// texts (no MTime when `mtime` < 0). False when the image cannot be read.
pub fn make_thumbnail(data: &[u8], source: &Path, out: &Path, size: u32, uri: &str, mtime: i64) -> bool {
    use image::{ImageDecoder, ImageReader};
    let decoder: Box<dyn ImageDecoder> = if data.is_empty() {
        let Ok(Ok(d)) = ImageReader::open(source).and_then(|r| r.with_guessed_format()).map(|r| r.into_decoder()) else { return false };
        Box::new(d)
    } else {
        let Ok(Ok(d)) = ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().map(|r| r.into_decoder()) else { return false };
        Box::new(d)
    };
    let mut decoder = decoder;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let Ok(mut img) = image::DynamicImage::from_decoder(decoder) else { return false };
    img.apply_orientation(orientation);
    if img.width() > size || img.height() > size {
        img = img.thumbnail(size, size);
    }
    let rgba = img.to_rgba8();
    let mut png = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png, rgba.width(), rgba.height());
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut texts = vec![("Thumb::URI", uri.to_string()), ("Software", "Koffer".to_string())];
        if mtime >= 0 {
            texts.push(("Thumb::MTime", mtime.to_string()));
        }
        for (k, v) in texts {
            if enc.add_text_chunk(k.to_string(), v).is_err() {
                return false;
            }
        }
        let Ok(mut w) = enc.write_header() else { return false };
        if w.write_image_data(rgba.as_raw()).is_err() || w.finish().is_err() {
            return false;
        }
    }
    write_private(out, &png)
}

/// Writes a file only its owner can read, in a folder only its owner can enter, all at once (a
/// temporary file renamed over it), as the thumbnail spec asks.
fn write_private(out: &Path, bytes: &[u8]) -> bool {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let Some(dir) = out.parent() else { return false };
    if std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).is_err() {
        return false;
    }
    let tmp = dir.join(format!(".{}.{}.tmp", out.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(), std::process::id()));
    let written = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp).and_then(|mut f| f.write_all(bytes));
    if written.is_err() || std::fs::rename(&tmp, out).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

/// Whether the thumbnail PNG at `out` exists and was made for a file with this mtime (any mtime when < 0).
pub fn thumbnail_valid(out: &Path, mtime: i64) -> bool {
    let Ok(file) = std::fs::File::open(out) else { return false };
    let Ok(reader) = png::Decoder::new(std::io::BufReader::new(file)).read_info() else { return false };
    if mtime < 0 {
        return true;
    }
    let want = mtime.to_string();
    let info = reader.info();
    info.uncompressed_latin1_text.iter().any(|t| t.keyword == "Thumb::MTime" && t.text == want)
        || info.compressed_latin1_text.iter().any(|t| t.keyword == "Thumb::MTime" && t.get_text().is_ok_and(|v| v == want))
        || info.utf8_text.iter().any(|t| t.keyword == "Thumb::MTime" && t.get_text().is_ok_and(|v| v == want))
}

/// "file:///..." URI of a local path, encoded the way the thumbnail spec hashes it (as GLib and
/// Qt do: everything but unreserved characters, sub-delimiters, ':', '@' and '/').
pub fn file_uri(path: &str) -> String {
    use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
    const KEEP: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-').remove(b'.').remove(b'_').remove(b'~').remove(b'!').remove(b'$').remove(b'&').remove(b'\'')
        .remove(b'(').remove(b')').remove(b'*').remove(b'+').remove(b',').remove(b';').remove(b'=').remove(b':').remove(b'@').remove(b'/');
    format!("file://{}", utf8_percent_encode(path, KEEP))
}

/// MD5 of a text, lowercase hex (thumbnail file names).
pub fn md5_hex(text: &str) -> String {
    use md5::Digest;
    md5::Md5::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// What to make thumbnails of: rows of a folder, or files of an opened archive.
pub enum Source {
    Disk(Vec<(String, PathBuf)>),
    /// the archive, and (row name, archive path, size, encrypted) of its files
    Archive(Box<Opened>, Vec<(String, String, u64, bool)>),
}

/// Finds or makes the thumbnails, handing (row name, file URL of the PNG) to `emit` in small
/// groups as they are ready. Stops early when `stale()` says the view moved on.
pub fn run(source: Source, stale: &dyn Fn() -> bool, emit: &mut dyn FnMut(Vec<(String, String)>)) {
    let mut batch = Batch { items: vec![], last: Instant::now(), emit };
    match source {
        Source::Disk(files) => {
            let dir = cache_home().join("thumbnails").join("normal");
            for (name, path) in files {
                if stale() {
                    return;
                }
                let Ok(md) = std::fs::metadata(&path) else { continue };
                let Some(mtime) = util::mtime_of(&md) else { continue };
                let p = path.to_string_lossy();
                let uri = file_uri(&p);
                let out = dir.join(format!("{}.png", md5_hex(&uri)));
                // any file type: Dolphin may have made one for videos or documents
                let ok = thumbnail_valid(&out, mtime) || (is_image(&name) && md.len() <= MAX_IMAGE && make_thumbnail(&[], &path, &out, SIZE, &uri, mtime));
                if ok {
                    batch.push(name, &out);
                }
            }
        }
        Source::Archive(mut arc, files) => {
            let in_memory = memarc::len(&arc.path).is_some() && !arc.path.exists();
            let dir = if in_memory { util::temp_root().join("thumbnails") } else { cache_home().join("koffer").join("thumbnails") };
            let (size, mtime) = std::fs::metadata(&arc.path).ok().map(|m| (m.len(), util::mtime_of(&m).unwrap_or(0))).unwrap_or((0, 0));
            let archive = arc.path.to_string_lossy().to_string();
            let mut missing = Vec::new();
            let mut names = std::collections::HashMap::new();
            for (name, inner, len, encrypted) in files {
                if !is_image(&name) || len > MAX_IMAGE || (encrypted && arc.password.is_none()) {
                    continue;
                }
                let out = dir.join(format!("{}.png", md5_hex(&format!("{archive}\n{size}\n{mtime}\n{inner}"))));
                if thumbnail_valid(&out, -1) {
                    batch.push(name, &out);
                } else {
                    names.insert(inner.clone(), (name, out));
                    missing.push(inner);
                }
            }
            batch.flush();
            if missing.is_empty() || stale() {
                return;
            }
            let ctx = Ctx::silent(Choice::No);
            let uri = format!("{}#", file_uri(&archive));
            let _ = ops::read_entries(&ctx, &mut arc, &missing, MAX_IMAGE, &mut |inner, data, _| {
                if stale() {
                    ctx.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    return;
                }
                let Some((name, out)) = names.get(inner) else { return };
                if make_thumbnail(&data, Path::new(""), out, SIZE, &format!("{uri}{inner}"), -1) {
                    batch.push(name.clone(), out);
                }
            });
        }
    }
    batch.flush();
}

/// Results go out every few items or a fraction of a second, so the view fills in steadily.
struct Batch<'a> {
    items: Vec<(String, String)>,
    last: Instant,
    emit: &'a mut dyn FnMut(Vec<(String, String)>),
}

impl Batch<'_> {
    fn push(&mut self, name: String, png: &Path) {
        self.items.push((name, file_uri(&png.to_string_lossy())));
        if self.items.len() >= 24 || self.last.elapsed() > Duration::from_millis(250) {
            self.flush();
        }
    }
    fn flush(&mut self) {
        if !self.items.is_empty() {
            (self.emit)(std::mem::take(&mut self.items));
        }
        self.last = Instant::now();
    }
}

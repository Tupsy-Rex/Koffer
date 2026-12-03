//! Archive entries and an index giving a virtual folder tree over them.

use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub path: String, // normalized, "/"-separated, no leading/trailing slash
    pub is_dir: bool,
    pub size: u64,
    pub packed: Option<u64>,
    pub mtime: Option<i64>,
    pub crc: String,
    pub method: String,
    pub attrs: String,
    pub encrypted: bool,
    pub synthetic: bool, // folder implied by a file path, not stored in the archive
    pub unsafe_path: bool, // stored path was absolute or contained ".." (extraction keeps it inside the destination)
}

#[derive(Clone, Debug, Default)]
pub struct Props {
    pub kind: String,
    pub method: String,
    pub comment: String,
    pub physical_size: Option<u64>,
    pub solid: bool,
    pub headers_encrypted: bool,
    pub multivolume: bool,
    pub volumes: u32,
    pub locked: bool,
    pub recovery: bool,
}

/// Absolute paths, Windows drive letters and ".." components try to escape the destination.
pub fn is_unsafe_raw(p: &str) -> bool {
    let s = p.replace('\\', "/");
    s.starts_with('/') || (s.len() > 1 && s.as_bytes()[1] == b':' && s.as_bytes()[0].is_ascii_alphabetic()) || s.split('/').any(|c| c == "..")
}

pub fn normalize(p: &str) -> String {
    let mut s = p.replace('\\', "/");
    while let Some(r) = s.strip_prefix("./") {
        s = r.to_string();
    }
    let s = s.trim_matches('/');
    // collapse duplicate slashes
    let mut out = String::with_capacity(s.len());
    let mut prev = false;
    for c in s.chars() {
        if c == '/' {
            if !prev {
                out.push(c);
            }
            prev = true;
        } else {
            out.push(c);
            prev = false;
        }
    }
    out
}

pub fn parent(p: &str) -> &str {
    match p.rfind('/') {
        Some(i) => &p[..i],
        None => "",
    }
}

pub fn base(p: &str) -> &str {
    match p.rfind('/') {
        Some(i) => &p[i + 1..],
        None => p,
    }
}

pub fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// `p` equals `root` or lies below it.
pub fn is_under(p: &str, root: &str) -> bool {
    root.is_empty() || p == root || (p.len() > root.len() && p.starts_with(root) && p.as_bytes()[root.len()] == b'/')
}

#[derive(Clone, Debug, Default)]
pub struct Index {
    pub entries: Vec<Entry>,
    children: HashMap<String, Vec<usize>>,
    by_path: HashMap<String, usize>,
    totals: HashMap<String, (u64, u64)>,
}

impl Index {
    pub fn new(raw: Vec<Entry>) -> Self {
        let mut idx = Index::default();
        for mut e in raw {
            e.unsafe_path = is_unsafe_raw(&e.path);
            e.path = normalize(&e.path);
            if e.path.is_empty() {
                continue;
            }
            if let Some(&i) = idx.by_path.get(&e.path) {
                // duplicate (e.g. updated tar member): keep the later one
                idx.entries[i] = e;
                continue;
            }
            idx.by_path.insert(e.path.clone(), idx.entries.len());
            idx.entries.push(e);
        }
        // synthesize missing parent folders
        let mut i = 0;
        while i < idx.entries.len() {
            let mut p = parent(&idx.entries[i].path).to_string();
            while !p.is_empty() && !idx.by_path.contains_key(&p) {
                idx.by_path.insert(p.clone(), idx.entries.len());
                idx.entries.push(Entry { path: p.clone(), is_dir: true, synthetic: true, ..Default::default() });
                p = parent(&p).to_string();
            }
            i += 1;
        }
        for (i, e) in idx.entries.iter().enumerate() {
            idx.children.entry(parent(&e.path).to_string()).or_default().push(i);
            if !e.is_dir {
                let mut p = parent(&e.path);
                loop {
                    let t = idx.totals.entry(p.to_string()).or_default();
                    t.0 += e.size;
                    t.1 += e.packed.unwrap_or(0);
                    if p.is_empty() {
                        break;
                    }
                    p = parent(p);
                }
            }
        }
        idx
    }

    pub fn children(&self, dir: &str) -> &[usize] {
        self.children.get(dir).map(|v| v.as_slice()).unwrap_or(&[])
    }

    pub fn get(&self, path: &str) -> Option<&Entry> {
        self.by_path.get(path).map(|&i| &self.entries[i])
    }

    pub fn is_dir(&self, path: &str) -> bool {
        path.is_empty() || self.get(path).map(|e| e.is_dir).unwrap_or(false)
    }

    /// (unpacked, packed) totals for everything under `dir`.
    pub fn dir_totals(&self, dir: &str) -> (u64, u64) {
        self.totals.get(dir).copied().unwrap_or((0, 0))
    }

    /// All entries equal to or under any of `paths` (empty = everything).
    pub fn under<'a>(&'a self, paths: &'a [String]) -> impl Iterator<Item = &'a Entry> + 'a {
        self.entries.iter().filter(move |e| paths.is_empty() || paths.iter().any(|p| is_under(&e.path, p)))
    }

    pub fn total_size(&self) -> u64 {
        self.dir_totals("").0
    }

    pub fn counts(&self) -> (usize, usize) {
        let files = self.entries.iter().filter(|e| !e.is_dir).count();
        (self.entries.len() - files, files)
    }

    pub fn any_encrypted(&self) -> bool {
        self.entries.iter().any(|e| e.encrypted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn index_synthesizes_dirs() {
        let idx = Index::new(vec![
            Entry { path: "a/b/c.txt".into(), size: 10, packed: Some(4), ..Default::default() },
            Entry { path: "./a/d.txt".into(), size: 5, ..Default::default() },
        ]);
        assert!(idx.get("a").unwrap().is_dir);
        assert!(idx.get("a/b").unwrap().synthetic);
        assert_eq!(idx.children("").len(), 1);
        assert_eq!(idx.children("a").len(), 2);
        assert_eq!(idx.dir_totals("a"), (15, 4));
        assert_eq!(idx.dir_totals(""), (15, 4));
        assert!(is_under("a/b", "a"));
        assert!(!is_under("ab", "a"));
    }
}

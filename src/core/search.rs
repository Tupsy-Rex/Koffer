//! Content search: plain text or regular expressions, in files on disk and inside archives.

use super::job::{Ctx, OpResult};
use super::ops::{self, Opened};
use super::util;
use regex::bytes::{Regex, RegexBuilder};
use std::path::Path;

/// Files larger than this are not searched.
pub const MAX_FILE: u64 = 256 * 1024 * 1024;
/// At most this much is extracted from one archive for a content search.
pub const MAX_PER_ARCHIVE: u64 = 2 * 1024 * 1024 * 1024;

pub struct Matcher {
    re: Option<Regex>,
}

impl Matcher {
    /// Empty `text` matches everything (name-only search). Plain text is matched literally.
    pub fn new(text: &str, regex: bool, match_case: bool) -> Result<Matcher, String> {
        if text.is_empty() {
            return Ok(Matcher { re: None });
        }
        let pattern = if regex { text.to_string() } else { regex::escape(text) };
        RegexBuilder::new(&pattern)
            .case_insensitive(!match_case)
            .multi_line(true)
            .build()
            .map(|re| Matcher { re: Some(re) })
            .map_err(|e| format!("Invalid regular expression: {e}"))
    }

    pub fn is_active(&self) -> bool {
        self.re.is_some()
    }

    pub fn is_match(&self, data: &[u8]) -> bool {
        self.re.as_ref().map(|r| r.is_match(data)).unwrap_or(true)
    }
}

pub fn grep_file(path: &Path, m: &Matcher) -> bool {
    match std::fs::metadata(path) {
        Ok(md) if md.is_file() && md.len() <= MAX_FILE => std::fs::read(path).map(|d| m.is_match(&d)).unwrap_or(false),
        _ => false,
    }
}

/// Searches the contents of `candidates` (archive paths of files) and returns those that match.
/// Encrypted entries are skipped unless the archive's password is known.
pub fn grep_archive(ctx: &Ctx, arc: &mut Opened, candidates: &[String], m: &Matcher) -> OpResult<Vec<String>> {
    let mut chosen = Vec::new();
    let mut budget = MAX_PER_ARCHIVE;
    for c in candidates {
        let Some(e) = arc.index.get(c) else { continue };
        if e.is_dir || e.size > MAX_FILE || e.size > budget || (e.encrypted && arc.password.is_none()) {
            continue;
        }
        budget -= e.size;
        chosen.push(c.clone());
    }
    if chosen.is_empty() {
        return Ok(vec![]);
    }
    let tmp = util::new_temp_dir("grep");
    let needed: u64 = chosen.iter().filter_map(|c| arc.index.get(c)).map(|e| e.size).sum();
    if let Err(m) = util::check_space(needed, &tmp) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(super::job::OpError::Failed(m));
    }
    let r = ops::extract_raw(ctx, arc, &chosen, &tmp).map(|_| chosen.iter().filter(|c| grep_file(&tmp.join(c), m)).cloned().collect());
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::job::Choice;
    use crate::core::ops::AddSpec;

    #[test]
    fn matcher_modes() {
        let plain = Matcher::new("a.b", false, false).unwrap();
        assert!(plain.is_match(b"xx A.B yy"));
        assert!(!plain.is_match(b"axb"), "plain text is literal, '.' is not a wildcard");
        let cased = Matcher::new("Hello", false, true).unwrap();
        assert!(!cased.is_match(b"hello"));
        let re = Matcher::new(r"^wor\w+$", true, false).unwrap();
        assert!(re.is_match(b"first\nWorld\n"), "regex, multi-line, case-insensitive");
        assert!(Matcher::new("(", true, false).is_err());
        assert!(!Matcher::new("", false, false).unwrap().is_active());
    }

    #[test]
    fn search_inside_archive() {
        let d = util::new_temp_dir("grep-test");
        std::fs::create_dir_all(d.join("src/docs")).unwrap();
        std::fs::write(d.join("src/docs/a.txt"), "the needle is here").unwrap();
        std::fs::write(d.join("src/docs/b.txt"), "nothing to see").unwrap();
        let ctx = Ctx::silent(Choice::No);
        let arc = d.join("g.zip");
        ops::add(&ctx, &AddSpec { archive: arc.to_string_lossy().into(), format: "zip".into(), level: 3, base_dir: d.join("src").to_string_lossy().into(), items: vec!["docs".into()], ..Default::default() }).unwrap();
        let mut o = ops::open(&ctx, &arc).unwrap();
        let files = vec!["docs/a.txt".to_string(), "docs/b.txt".to_string()];
        let hits = grep_archive(&ctx, &mut o, &files, &Matcher::new("NEEDLE", false, false).unwrap()).unwrap();
        assert_eq!(hits, vec!["docs/a.txt".to_string()]);
    }
}

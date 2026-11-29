//! The agent skills mirrors (`AGENTS.md`): `.github/skills/`, `.claude/skills/` and
//! `.vibe/skills/` must be byte-for-byte copies of the canonical `.agents/skills/`. The check
//! lives here, in a default workspace member, so a plain `cargo test` catches a drifted mirror;
//! `cargo xtask skills --sync` repairs it.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Every file under `dir` by its `/`-separated relative path, with its bytes.
fn tree(dir: &Path, prefix: &str, out: &mut BTreeMap<String, Vec<u8>>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries {
        let path = entry.expect("a directory entry").path();
        let name = path.file_name().expect("a file name").to_string_lossy().into_owned();
        let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        if path.is_dir() {
            tree(&path, &rel, out);
        } else {
            out.insert(rel, fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())));
        }
    }
}

fn files(rel: &str) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    tree(&Path::new(ROOT).join(rel), "", &mut out);
    out
}

#[test]
fn the_skills_mirrors_match_the_canonical_copy() {
    let canonical = files(".agents/skills");
    assert!(!canonical.is_empty(), ".agents/skills holds the skills");
    for mirror in [".github/skills", ".claude/skills", ".vibe/skills"] {
        let copy = files(mirror);
        let mut drifted: Vec<&String> = canonical.keys().chain(copy.keys()).filter(|p| canonical.get(*p) != copy.get(*p)).collect();
        drifted.sort();
        drifted.dedup();
        assert!(drifted.is_empty(), "{mirror} differs from .agents/skills (run `cargo xtask skills --sync`): {drifted:?}");
    }
}

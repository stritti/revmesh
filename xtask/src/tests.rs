//! Tests for the parts of xtask that run without cargo, the wasm target or `solidcraft-cli`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::path::PathBuf;

use revmesh_core::Locale;
use revmesh_core::design::Param;

use super::{
    Package, driving_angles, driving_lengths, file_tree, hole_matches, holes_assignable, module_file, repository, skills, tree_diff,
    write_tree, zip_package,
};

/// A fresh, empty folder for one test, removed again when the guard drops.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("revmesh-xtask-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create the temp folder");
        Self(dir)
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().expect("a parent")).expect("create the parent");
        fs::write(path, text).expect("write the file");
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn driving_lengths_prefer_sketch_sides() {
    let params = vec![
        Param::user("base_z", 5.0),
        Param::user("outline_1", 40.0),
        Param::user_expr("outline_2", "outline_1 / 2"),
        Param::model("outline_3", "12 mm"),
        Param::user("pocket_x", 8.5),
    ];
    assert_eq!(driving_lengths(&params), vec![("outline_1".to_owned(), 40.0), ("pocket_x".to_owned(), 8.5)]);
}

#[test]
fn driving_lengths_fall_back_to_the_first_base_length() {
    let params = vec![Param::user("hole_d", 3.0), Param::user("base_x", 60.0), Param::user("base_y", 40.0)];
    assert_eq!(driving_lengths(&params), vec![("base_x".to_owned(), 60.0)]);
    assert!(driving_lengths(&[Param::user("hole_d", 3.0)]).is_empty(), "no driving length");
}

#[test]
fn driving_angles_are_the_sketch_angles() {
    let params = vec![
        Param::angle("outline_angle", 30.0),
        Param::angle("ellipse_1_angle", 15.0),
        Param::angle("draft", 2.0),
        Param::user("outline_1", 40.0),
        Param::model_angle("cutout_1_angle", "45 deg"),
    ];
    assert_eq!(driving_angles(&params), vec![("outline_angle".to_owned(), 30.0), ("ellipse_1_angle".to_owned(), 15.0)]);
}

#[test]
fn repository_reads_the_workspace_url() {
    let root = TempDir::new("repository");
    assert_eq!(repository(&root.0), "stritti/revmesh", "no Cargo.toml: the fallback");
    root.write("Cargo.toml", "[workspace.package]\nrepository = \"https://github.com/someone/fork\"\n");
    assert_eq!(repository(&root.0), "someone/fork");
}

#[test]
fn module_file_must_be_a_bare_wasm_name() {
    let root = TempDir::new("module");
    let package = Package { crate_name: "demo", dir: "plugin/demo" };
    for (module, ok) in [("demo.wasm", true), ("sub/demo.wasm", false), ("demo.js", false)] {
        root.write("plugin/demo/plugin.json", &format!(r#"{{"runtime": {{"module": "{module}"}}}}"#));
        assert_eq!(module_file(&root.0, &package).is_ok(), ok, "{module}");
    }
    root.write("plugin/demo/plugin.json", "{}");
    assert!(module_file(&root.0, &package).is_err(), "no module named");
}

#[test]
fn zip_package_holds_the_manifest_component_and_icons() {
    let root = TempDir::new("zip");
    let package = Package { crate_name: "demo", dir: "plugin/demo" };
    root.write("plugin/demo/plugin.json", r#"{"id": "demo", "version": "1.2.3", "runtime": {"module": "demo.wasm"}}"#);
    root.write("plugin/demo/demo.wasm", "\0asm");
    root.write("plugin/demo/icons/b.svg", "<svg/>");
    root.write("plugin/demo/icons/a.svg", "<svg/>");
    root.write("plugin/demo/tests/case.json", "{}");

    let en = zip_package(&root.0, &package, Locale::En).expect("the English package");
    assert!(en.ends_with("target/dist/demo-1.2.3.zip"), "{}", en.display());
    let de = zip_package(&root.0, &package, Locale::De).expect("the German package");
    assert!(de.ends_with("target/dist/demo-1.2.3-de.zip"), "{}", de.display());

    let mut zip = zip::ZipArchive::new(fs::File::open(&en).expect("open the zip")).expect("read the zip");
    let names: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).expect("an entry").name().expect("a name").into_owned()).collect();
    assert_eq!(names, ["plugin.json", "demo.wasm", "icons/a.svg", "icons/b.svg"], "no tests, icons sorted");
    let mut manifest = String::new();
    zip.by_name("plugin.json").expect("the manifest").read_to_string(&mut manifest).expect("read the manifest");
    let manifest: serde_json::Value = serde_json::from_str(&manifest).expect("JSON");
    assert_eq!(manifest["id"], "demo");
}

#[test]
fn tree_diff_names_changed_missing_and_extra_files() {
    let tree = |files: &[(&str, &str)]| -> BTreeMap<String, Vec<u8>> {
        files.iter().map(|(p, t)| ((*p).to_owned(), t.as_bytes().to_vec())).collect()
    };
    let want = tree(&[("a/SKILL.md", "one"), ("b/SKILL.md", "two"), ("c/SKILL.md", "three")]);
    let have = tree(&[("a/SKILL.md", "one"), ("b/SKILL.md", "TWO"), ("d/SKILL.md", "four")]);
    assert_eq!(tree_diff(&want, &have), ["b/SKILL.md", "c/SKILL.md", "d/SKILL.md"]);
    assert!(tree_diff(&want, &want).is_empty(), "identical trees");
}

#[test]
fn file_tree_round_trips_through_write_tree() {
    let root = TempDir::new("tree");
    root.write("src/a/SKILL.md", "one");
    root.write("src/a/references/notes.md", "two");
    let tree = file_tree(&root.0.join("src")).expect("read the tree");
    assert_eq!(tree.keys().collect::<Vec<_>>(), ["a/SKILL.md", "a/references/notes.md"]);
    root.write("dst/stale.md", "old");
    write_tree(&root.0.join("dst"), &tree).expect("write the tree");
    assert_eq!(file_tree(&root.0.join("dst")).expect("read it back"), tree, "the stale file is gone");
    assert!(file_tree(&root.0.join("missing")).expect("a missing folder").is_empty());
}

#[test]
fn skills_check_fails_on_drift_and_sync_repairs_it() {
    let root = TempDir::new("skills");
    for dir in [".agents", ".github", ".claude", ".vibe"] {
        root.write(&format!("{dir}/skills/demo/SKILL.md"), "same");
    }
    skills(&root.0, false).expect("in sync");
    root.write(".claude/skills/demo/SKILL.md", "edited in a mirror");
    let error = skills(&root.0, false).expect_err("drift");
    assert!(error.contains(".claude/skills/demo/SKILL.md"), "{error}");
    skills(&root.0, true).expect("sync");
    skills(&root.0, false).expect("in sync again");
}

#[test]
fn hole_matches_in_the_defined_coordinate_order() {
    assert!(hole_matches(10.0, 20.0, 4.0, 10.0, 20.0, 4.0, 0.2));
    assert!(hole_matches(10.1, 19.9, 4.1, 10.0, 20.0, 4.0, 0.2));
}

#[test]
fn hole_matches_rejects_a_transposed_position() {
    // Expected centre (10, 20): a rebuilt hole at (20, 10) must not match.
    assert!(!hole_matches(20.0, 10.0, 4.0, 10.0, 20.0, 4.0, 0.2));
    // Nor a wrong diameter at the right position.
    assert!(!hole_matches(10.0, 20.0, 6.0, 10.0, 20.0, 4.0, 0.2));
}

#[test]
fn holes_assignable_requires_a_one_to_one_match() {
    let expected = vec![(10.0, 10.0, 4.0), (10.3, 10.0, 4.0)];
    // Both expectations fall within tol of the first rebuilt hole, leaving the second unchecked.
    let actual = vec![(10.15, 10.0, 4.0), (20.0, 20.0, 4.0)];
    assert!(!holes_assignable(&expected, &actual, 0.2));
    let actual_ok = vec![(10.0, 10.0, 4.0), (10.3, 10.0, 4.0)];
    assert!(holes_assignable(&expected, &actual_ok, 0.2));
    // Different counts are never assignable.
    assert!(!holes_assignable(&expected, &actual_ok[..1], 0.2));
}

mod design_format_tests {
    use super::super::design_format::{BodySignature, compare, differences, fixtures, saved_format, signatures};
    use revmesh_core::design::FORMAT;

    #[test]
    fn the_saved_format_is_read_from_the_design() {
        assert_eq!(saved_format(r#"{"format": "solidcraft/84", "features": []}"#).as_deref(), Some("solidcraft/84"));
        assert_eq!(saved_format(r#"{"features": []}"#), None);
        assert_eq!(saved_format("not json"), None);
    }

    #[test]
    fn the_gate_fails_while_the_host_saves_another_format() {
        assert!(compare(FORMAT).is_ok());
        let error = compare("solidcraft/999").expect_err("another format fails");
        assert!(error.contains("solidcraft/999") && error.contains(FORMAT), "{error}");
        assert!(error.contains("cargo xtask design-format --from"), "{error}");
    }

    fn body(name: &str, volume: f64) -> BodySignature {
        BodySignature { name: name.into(), faces: 6, edges: 12, volume, area: 240.0 }
    }

    #[test]
    fn signatures_are_read_from_an_eval_reply_sorted_by_name() {
        let eval = serde_json::json!({"bodies": [
            {"name": "Body2", "faces": 6, "edges": 12, "volume_mm3": 50.0, "area_mm2": 240.0},
            {"name": "Body1", "faces": 6, "edges": 12, "volume_mm3": 100.0, "area_mm2": 240.0},
        ]});
        assert_eq!(signatures(&eval), vec![body("Body1", 100.0), body("Body2", 50.0)]);
        assert_eq!(signatures(&serde_json::json!({})), Vec::<BodySignature>::new());
    }

    #[test]
    fn rebuilds_differ_only_beyond_rounding() {
        assert_eq!(differences(&[body("Body1", 100.0)], &[body("Body1", 100.000_000_01)]), Vec::<String>::new());
        assert_eq!(differences(&[body("Body1", 100.0)], &[body("Body1", 101.0)]).len(), 1);
        assert_eq!(differences(&[body("Body1", 100.0)], &[]).len(), 1);
        let mut renamed = body("Body1", 100.0);
        renamed.name = "Body3".into();
        assert_eq!(differences(&[body("Body1", 100.0)], &[renamed]).len(), 1);
    }

    #[test]
    fn the_equivalence_imports_every_mesh_fixture() {
        let meshes = fixtures(&super::super::workspace_root()).expect("the fixture folders exist");
        assert!(meshes.iter().any(|m| m.ends_with("plugin/revmesh/tests/plate-holes.stl")), "{meshes:?}");
        assert!(meshes.iter().any(|m| m.ends_with("examples/corner-plate.stl")), "{meshes:?}");
        assert!(meshes.iter().all(|m| m.extension().is_some_and(|e| matches!(e.to_str(), Some("stl" | "obj" | "ply")))));
        assert!(meshes.windows(2).all(|w| w[0] <= w[1]), "sorted");
    }
}

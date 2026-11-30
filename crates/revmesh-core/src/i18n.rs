//! The texts revmesh shows the user, in English (the default) and German.
//!
//! Each language is a flat JSON catalog of message id → text in `crates/revmesh-core/locales/`
//! (the layout SolidCraft uses for its own catalogs). A text may hold `{name}` placeholders that
//! [`Locale::format`] fills in. A message missing from a catalog falls back to English, and an
//! id missing from English too is shown as the id itself.
//!
//! SolidCraft shows a plugin's manifest texts as the manifest has them and tells the plugin
//! nothing about the app's language, so the language is chosen when the plugin is packaged:
//! `cargo xtask dist` builds one package per locale, with [`localize_manifest`] applied to
//! `plugin.json` and the plugin component built with `REVMESH_LOCALE` set to the locale's code.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::sync::OnceLock;

type Catalog = BTreeMap<String, String>;

/// A language revmesh speaks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Locale {
    /// English, the default and the fallback for every missing message.
    #[default]
    En,
    /// German.
    De,
}

impl Locale {
    /// Every locale, English first.
    pub const ALL: [Self; 2] = [Self::En, Self::De];

    /// The locale's language code, as in `locales/<code>.json`.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
        }
    }

    /// The locale for a language tag such as `de` or `de-AT` (exact, then by base language);
    /// `None` for a language revmesh does not speak.
    #[must_use]
    pub fn from_code(tag: &str) -> Option<Self> {
        let base = tag.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase();
        Self::ALL.into_iter().find(|l| l.code() == base)
    }

    fn catalog(self) -> &'static Catalog {
        static EN: OnceLock<Catalog> = OnceLock::new();
        static DE: OnceLock<Catalog> = OnceLock::new();
        let (cell, json) = match self {
            Self::En => (&EN, include_str!("../locales/en.json")),
            Self::De => (&DE, include_str!("../locales/de.json")),
        };
        // The catalogs are compiled in and checked by the tests, so they always parse; an
        // empty catalog (every text falls back) is the safe answer if one ever did not.
        cell.get_or_init(|| serde_json::from_str(json).unwrap_or_default())
    }

    /// The text of message `id`: this locale's, else English, else `id` itself.
    #[must_use]
    pub fn text(self, id: &str) -> &str {
        self.catalog().get(id).or_else(|| Self::En.catalog().get(id)).map_or(id, String::as_str)
    }

    /// The text of message `id` with each `{name}` replaced by its value.
    #[must_use]
    pub fn format(self, id: &str, args: &[(&str, &dyn Display)]) -> String {
        let mut text = self.text(id).to_owned();
        for (name, value) in args {
            text = text.replace(&format!("{{{name}}}"), &value.to_string());
        }
        text
    }

    /// A number already formatted with a decimal point (`2.5`), written the way this locale
    /// writes decimals (`2,5` in German).
    #[must_use]
    pub fn decimal(self, number: &str) -> String {
        match self {
            Self::En => number.to_owned(),
            Self::De => number.replace('.', ","),
        }
    }
}

/// Puts `locale`'s texts into a parsed `plugin.json`: the description (`manifest.<id>.description`,
/// falling back to `manifest.description` for the importer package), each entry's title and
/// description (`manifest.<entry>.title` and `.description`) and its option titles and
/// descriptions (`manifest.<entry>.<option>.title` and `.description`), and each docked panel's
/// title (`manifest.panel.<panel>.title`) and labels: a button's by the entry it runs, a table
/// column's or form field's by its key (`manifest.panel.<panel>.<entry or key>`). Texts without a message
/// in the catalog stay as they are; option values (`enum`, `default`) are never touched, as the
/// plugin parses them.
pub fn localize_manifest(manifest: &mut serde_json::Value, locale: Locale) {
    let translated = |id: String| {
        let text = locale.text(&id);
        (text != id).then(|| text.to_owned())
    };
    let id = manifest.get("id").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
    if let Some(text) = translated(format!("manifest.{id}.description")).or_else(|| translated("manifest.description".into())) {
        manifest["description"] = text.into();
    }
    let Some(entries) = manifest.pointer_mut("/runtime/entries").and_then(serde_json::Value::as_array_mut) else {
        return;
    };
    for entry in entries.iter_mut() {
        let name = entry["name"].as_str().unwrap_or_default().to_owned();
        if let Some(schema) = entry.get_mut("input_schema") {
            for field in ["title", "description"] {
                if schema.get(field).is_some()
                    && let Some(text) = translated(format!("manifest.{name}.{field}"))
                {
                    schema[field] = text.into();
                }
            }
        }
        let Some(properties) = entry.pointer_mut("/input_schema/properties").and_then(serde_json::Value::as_object_mut) else {
            continue;
        };
        for (option, schema) in properties {
            for field in ["title", "description"] {
                if schema.get(field).is_some()
                    && let Some(text) = translated(format!("manifest.{name}.{option}.{field}"))
                {
                    schema[field] = text.into();
                }
            }
        }
    }
    let Some(panels) = manifest.pointer_mut("/runtime/ui/panels").and_then(serde_json::Value::as_array_mut) else {
        return;
    };
    for panel in panels {
        let id = panel["id"].as_str().unwrap_or_default().to_owned();
        let put = |value: &mut serde_json::Value, key: &str| {
            if let Some(text) = translated(format!("manifest.panel.{id}.{key}")) {
                *value = text.into();
            }
        };
        if panel.get("title").is_some() {
            put(&mut panel["title"], "title");
        }
        let nodes = panel.pointer_mut("/layout/nodes").and_then(serde_json::Value::as_array_mut).into_iter().flatten();
        for widget in nodes.filter_map(|node| node.get_mut("widget").and_then(serde_json::Value::as_object_mut)) {
            for (kind, spec) in widget.iter_mut() {
                // Buttons are named for the entry they run, columns and fields for their key.
                let (labelled, key): (Vec<&mut serde_json::Value>, &str) = match kind.as_str() {
                    "toolbar" => (spec.as_array_mut().into_iter().flatten().collect(), "entry"),
                    "button" => (vec![spec], "entry"),
                    "table" => (spec.get_mut("columns").and_then(serde_json::Value::as_array_mut).into_iter().flatten().collect(), "key"),
                    "form" => (spec.get_mut("fields").and_then(serde_json::Value::as_array_mut).into_iter().flatten().collect(), "key"),
                    _ => continue,
                };
                for item in labelled {
                    let name = item[key].as_str().unwrap_or_default().to_owned();
                    if item.get("label").is_some() {
                        put(&mut item["label"], &name);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn placeholders(text: &str) -> Vec<&str> {
        let mut names: Vec<&str> = text.split('{').skip(1).filter_map(|s| s.split_once('}').map(|(name, _)| name)).collect();
        names.sort_unstable();
        names
    }

    #[test]
    fn every_catalog_parses_and_matches_english() {
        let en = Locale::En.catalog();
        assert!(!en.is_empty(), "the English catalog parses");
        for locale in Locale::ALL {
            let catalog = locale.catalog();
            for (id, text) in catalog {
                let english = en.get(id).unwrap_or_else(|| panic!("{}: {id} is not an English message", locale.code()));
                assert_eq!(placeholders(text), placeholders(english), "{}: {id} has other placeholders", locale.code());
                assert!(!text.trim().is_empty(), "{}: {id} is empty", locale.code());
            }
            for id in en.keys() {
                assert!(catalog.contains_key(id), "{}: {id} is not translated", locale.code());
            }
        }
    }

    #[test]
    fn texts_fall_back_to_english_then_to_the_id() {
        assert_eq!(Locale::De.text("progress.done"), "Fertig");
        assert_eq!(Locale::En.text("progress.done"), "Done");
        assert_eq!(Locale::De.text("no.such.message"), "no.such.message");
        assert_eq!(Locale::En.format("report.mesh.summary", &[("triangles", &12)]), "A mesh of 12 triangles");
        assert_eq!(Locale::De.format("report.mesh.summary", &[("triangles", &12)]), "Ein Netz aus 12 Dreiecken");
    }

    #[test]
    fn locales_come_from_language_tags() {
        assert_eq!(Locale::from_code("de"), Some(Locale::De));
        assert_eq!(Locale::from_code("de-AT"), Some(Locale::De));
        assert_eq!(Locale::from_code("EN_gb"), Some(Locale::En));
        assert_eq!(Locale::from_code("fr"), None);
        assert_eq!(Locale::from_code(""), None);
        assert_eq!(Locale::default(), Locale::En);
        assert_eq!(Locale::De.decimal("2.5"), "2,5");
        assert_eq!(Locale::En.decimal("2.5"), "2.5");
    }

    fn plugin_json(path: &str) -> serde_json::Value {
        let full = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&fs::read_to_string(&full).expect("plugin.json reads")).expect("plugin.json parses")
    }

    const MANIFESTS: &[&str] = &["../../plugin/revmesh/plugin.json", "../../plugin/revmesh-convert/plugin.json"];

    #[test]
    fn the_english_catalog_holds_the_manifest_texts() {
        // Each package's plugin.json is its English manifest: localizing it to English changes
        // nothing, so the catalog and the manifests cannot drift apart.
        for path in MANIFESTS {
            let original = plugin_json(path);
            let mut manifest = original.clone();
            localize_manifest(&mut manifest, Locale::En);
            assert_eq!(manifest, original, "{path}");
        }
    }

    #[test]
    fn each_package_points_to_the_other_within_the_hosts_limit() {
        // SolidCraft allows only one kind of entry per plugin, so the importer and the convert
        // command ship as two packages; each card says to install the other one too.
        for locale in Locale::ALL {
            for (path, other) in MANIFESTS.iter().zip(["revmesh-convert", "revmesh"]) {
                let mut manifest = plugin_json(path);
                localize_manifest(&mut manifest, locale);
                let description = manifest["description"].as_str().expect("description");
                let mentions_other = description
                    .split(|c: char| !(c.is_alphanumeric() || c == '-'))
                    .any(|word| word == other || word.strip_suffix("-Importer") == Some(other));
                assert!(mentions_other, "{path} ({locale:?}) names {other}: {description}");
                // SolidCraft refuses descriptions over 240 characters.
                assert!(description.chars().count() <= 240, "{path} ({locale:?})");
            }
        }
    }

    #[test]
    fn the_german_manifest_translates_texts_but_not_values() {
        let mut manifest = plugin_json(MANIFESTS[0]);
        localize_manifest(&mut manifest, Locale::De);
        let properties = &manifest["runtime"]["entries"][0]["input_schema"]["properties"];
        // The import decides itself whether to recognise; the dialog only asks for the units.
        assert!(properties.get("mode").is_none());
        let units = &properties["units"];
        assert_eq!(units["title"], "Einheiten");
        assert!(units["description"].as_str().expect("description").starts_with("Netzdateien sind einheitenlos"));
        assert_eq!(units["enum"], serde_json::json!(["mm", "inch"]));
        assert_eq!(units["default"], "mm");
        assert!(manifest["description"].as_str().expect("description").starts_with("Öffnet STL-, OBJ- und PLY-Netze"));
        assert_eq!(manifest["id"], "revmesh");
        // SolidCraft refuses descriptions over 240 characters.
        assert!(manifest["description"].as_str().expect("description").chars().count() <= 240);

        // The convert package's manifest gets its own description and its entry's texts.
        let mut convert = plugin_json(MANIFESTS[1]);
        localize_manifest(&mut convert, Locale::De);
        assert_eq!(convert["id"], "revmesh-convert");
        assert!(convert["description"].as_str().expect("description").starts_with("Konvertiert einen Mesh-Body"));
        assert!(convert["description"].as_str().expect("description").chars().count() <= 240);
        let body = &convert["runtime"]["entries"][0]["input_schema"]["properties"]["body"];
        assert_eq!(body["title"], "Zu konvertierender Body");
        assert_eq!(body["x-solidcraft-selection"], serde_json::json!({"version": 1, "accept": ["body"]}));
        assert_eq!(convert["runtime"]["entries"][0]["effect"], "edit");
        // The panel entries and the docked panel's title, buttons, columns and field.
        assert_eq!(convert["runtime"]["entries"][1]["input_schema"]["title"], "Mesh-Bodies");
        let panel = &convert["runtime"]["ui"]["panels"][0];
        assert_eq!(panel["title"], "Mesh-Bodies");
        let nodes = &panel["layout"]["nodes"];
        assert_eq!(nodes[1]["widget"]["toolbar"][0]["label"], "Konvertieren");
        assert_eq!(nodes[1]["widget"]["toolbar"][0]["entry"], "convert-selected", "entry names stay");
        assert_eq!(nodes[1]["widget"]["toolbar"][1]["label"], "Aktualisieren");
        assert_eq!(nodes[2]["widget"]["form"]["fields"][0]["label"], "Status");
        assert_eq!(nodes[3]["widget"]["table"]["columns"][1]["label"], "Konvertierbar");
        assert_eq!(nodes[3]["widget"]["table"]["columns"][1]["key"], "convertible", "keys stay");
    }

    #[test]
    fn manifests_without_entries_or_options_are_left_alone() {
        let mut bare = serde_json::json!({ "description": "x" });
        localize_manifest(&mut bare, Locale::De);
        assert!(bare["description"].as_str().expect("description").starts_with("Öffnet"));
        let mut no_schema = serde_json::json!({ "runtime": { "entries": [{ "name": "stl" }] } });
        localize_manifest(&mut no_schema, Locale::De);
        assert_eq!(no_schema["runtime"]["entries"][0], serde_json::json!({ "name": "stl" }));
        let mut unknown = serde_json::json!({ "runtime": { "entries": [{ "name": "obj", "input_schema": { "properties": { "units": { "title": "Units" } } } }] } });
        localize_manifest(&mut unknown, Locale::De);
        assert_eq!(unknown["runtime"]["entries"][0]["input_schema"]["properties"]["units"]["title"], "Units");
    }
}

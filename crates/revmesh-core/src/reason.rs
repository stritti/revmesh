//! Why a recogniser refused a mesh, in a form every catalog can translate. A [`Reason`] is a
//! message id (`reason.*` in `locales/<lang>.json`) plus the values of its `{name}`
//! placeholders; the import puts [`Reason::message`] into the loss report in the package's
//! language, so a German user reads a German reason.

use std::fmt;

use crate::i18n::Locale;

/// Why a mesh was not recognised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason {
    id: &'static str,
    args: Vec<(&'static str, String)>,
}

impl Reason {
    /// The reason with catalog id `id` (`reason.*`) and no placeholders.
    #[must_use]
    pub const fn new(id: &'static str) -> Self {
        Self { id, args: Vec::new() }
    }

    /// Sets the value of placeholder `{name}`.
    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl fmt::Display) -> Self {
        self.args.push((name, value.to_string()));
        self
    }

    /// The catalog id.
    #[must_use]
    pub fn id(&self) -> &'static str {
        self.id
    }

    /// The reason in `locale`'s words.
    #[must_use]
    pub fn message(&self, locale: Locale) -> String {
        let args: Vec<(&str, &dyn fmt::Display)> = self.args.iter().map(|(n, v)| (*n, v as &dyn fmt::Display)).collect();
        locale.format(self.id, &args)
    }
}

/// The English words.
impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(Locale::En))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_is_translated_with_its_values() {
        let r = Reason::new("reason.stack.too_many_facets").with("max", 100_000);
        assert_eq!(r.id(), "reason.stack.too_many_facets");
        assert!(r.to_string().contains("100000"), "{r}");
        assert_ne!(r.message(Locale::De), r.message(Locale::En), "German has its own words");
        assert!(r.message(Locale::De).contains("100000"));
    }

    #[test]
    fn every_reason_id_in_the_code_is_in_the_catalog() {
        // Each `Reason::new("…")` id in the sources must be an English message: a missing one
        // would show the bare id to the user.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![root];
        let mut ids = Vec::new();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).expect("src reads") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).expect("a source file reads");
                    for part in text.split("Reason::new(\"").skip(1) {
                        if let Some((id, _)) = part.split_once('"') {
                            ids.push(id.to_owned());
                        }
                    }
                }
            }
        }
        assert!(ids.len() > 40, "the scan finds the reasons: {}", ids.len());
        for id in ids.iter().filter(|id| id.starts_with("reason.")) {
            assert_ne!(Locale::En.text(id), id, "{id} is not in locales/en.json");
        }
    }
}

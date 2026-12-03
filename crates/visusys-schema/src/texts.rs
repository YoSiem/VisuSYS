//! Localized texts (`translatedtexts` files).

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use visusys_archive::Node;

/// Texts of one text-list entry: the default (English) text and the
/// translations by language code (`de`, `en`, `en-US`, `zh-CHS`, …).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEntry {
    /// The `Default` text (English).
    pub default: Option<String>,
    /// Language code → text. The key `<Default>` also occurs.
    pub languages: BTreeMap<String, String>,
}

impl TextEntry {
    /// The text for `lang` with fallback: exact code, base language
    /// (`en-US` → `en`), regional English for `en`, `<Default>`, `Default`.
    pub fn get(&self, lang: &str) -> Option<&str> {
        let l = &self.languages;
        l.get(lang)
            .or_else(|| lang.split_once('-').and_then(|(base, _)| l.get(base)))
            .or_else(|| if lang == "en" { l.get("en-US") } else { None })
            .or_else(|| l.get("<Default>"))
            .map(String::as_str)
            .or(self.default.as_deref())
    }
}

/// All texts of a repository, addressed by text id `List.Entry`
/// (e.g. `TL_ElementProperties.XCoordinate`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextCatalog {
    entries: HashMap<String, TextEntry>,
}

impl TextCatalog {
    /// An empty catalog.
    pub fn new() -> Self {
        TextCatalog::default()
    }

    /// Adds every entry of a decoded `translatedtexts` archive. Entries that
    /// already exist are kept (the same entry appears under several
    /// libraries with identical texts).
    ///
    /// Two layouts exist: the profile file (`Libraries` → library →
    /// `TextLists` → list name → `Entries`) and the file of an HTML5 control,
    /// which is a single text list (`Name`, `Entries`).
    pub fn add_archive(&mut self, root: &Node) {
        if let Some(entries) = root.field("Entries") {
            let name = root.field("Name").and_then(Node::as_str).unwrap_or("");
            self.add_list(name, entries);
            return;
        }
        let Some(libs) = root.field("Libraries") else {
            return;
        };
        for lib in libs.entries() {
            let Some(lists) = lib.value.field("TextLists") else {
                continue;
            };
            for list in lists.entries() {
                if let (Some(list_name), Some(entries)) =
                    (list.key.as_str(), list.value.field("Entries"))
                {
                    self.add_list(list_name, entries);
                }
            }
        }
    }

    fn add_list(&mut self, list_name: &str, entries: &Node) {
        for e in entries.entries() {
            let Some(entry_id) = e.key.as_str() else {
                continue;
            };
            let key = format!("{list_name}.{entry_id}");
            if self.entries.contains_key(&key) {
                continue;
            }
            let mut te = TextEntry {
                default: e
                    .value
                    .field("Default")
                    .and_then(Node::as_str)
                    .map(str::to_string),
                languages: BTreeMap::new(),
            };
            if let Some(lt) = e.value.field("LanguageTexts") {
                for x in lt.entries() {
                    if let (Some(k), Some(v)) = (x.key.as_str(), x.value.as_str()) {
                        te.languages.insert(k.to_string(), v.to_string());
                    }
                }
            }
            self.entries.insert(key, te);
        }
    }

    /// Inserts or replaces an entry.
    pub fn insert(&mut self, id: impl Into<String>, entry: TextEntry) {
        self.entries.insert(id.into(), entry);
    }

    /// The entry for a text id. Ids without a list prefix are looked up in
    /// `TL_ElementProperties`.
    pub fn entry(&self, id: &str) -> Option<&TextEntry> {
        self.entries.get(id).or_else(|| {
            if id.contains('.') {
                None
            } else {
                self.entries.get(&format!("TL_ElementProperties.{id}"))
            }
        })
    }

    /// The text of `id` in `lang` (with the fallbacks of [`TextEntry::get`]).
    pub fn get(&self, id: &str, lang: &str) -> Option<&str> {
        self.entry(id)?.get(lang)
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` if there are no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// All languages occurring in the catalog.
    pub fn languages(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .entries
            .values()
            .flat_map(|e| e.languages.keys().cloned())
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// Iterates `(id, entry)` in unspecified order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &TextEntry)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallbacks() {
        let mut e = TextEntry {
            default: Some("Width".into()),
            languages: BTreeMap::new(),
        };
        e.languages.insert("de".into(), "Breite".into());
        e.languages.insert("en-US".into(), "Width (US)".into());
        assert_eq!(e.get("de"), Some("Breite"));
        assert_eq!(e.get("de-AT"), Some("Breite"));
        assert_eq!(e.get("en"), Some("Width (US)"));
        assert_eq!(e.get("fr"), Some("Width"));
    }
}

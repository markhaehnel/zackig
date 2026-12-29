use crate::normalize_key;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct AppId(pub String);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppEntry {
    pub id: AppId,
    pub name: String,
    pub can_reveal: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Indexed {
    pub entry: AppEntry,
    pub key: String,
    pub id_key: String,
    pub initials: String,
    pub starts: Vec<usize>,
    pub chars: Vec<char>,
}

impl Indexed {
    fn new(entry: AppEntry) -> Self {
        let key = normalize_key(&entry.name);
        let mut initials = String::new();
        let mut starts = Vec::new();
        let mut boundary = true;
        for (i, ch) in key.char_indices() {
            if boundary && ch.is_alphanumeric() {
                starts.push(i);
                initials.push(ch);
            }
            boundary = !ch.is_alphanumeric();
        }
        Self {
            id_key: normalize_key(&entry.id.0),
            entry,
            chars: key.chars().collect(),
            key,
            initials,
            starts,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Catalog(pub(crate) BTreeMap<AppId, Indexed>);

impl Catalog {
    pub fn new(entries: impl IntoIterator<Item = AppEntry>) -> Self {
        Self(
            entries
                .into_iter()
                .map(|entry| (entry.id.clone(), Indexed::new(entry)))
                .collect(),
        )
    }

    pub fn get(&self, id: &AppId) -> Option<&AppEntry> {
        self.0.get(id).map(|app| &app.entry)
    }

    pub fn entries(&self) -> impl Iterator<Item = &AppEntry> {
        self.0.values().map(|app| &app.entry)
    }
}

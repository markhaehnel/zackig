use zackig_core::{AppEntry, AppId, Catalog};

pub fn catalog() -> Catalog {
    let doc = include_str!("apps.toml")
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    Catalog::new(doc.iter().map(|(id, name)| AppEntry {
        id: AppId(id.to_owned()),
        name: name.as_str().unwrap().to_owned(),
        can_reveal: true,
    }))
}

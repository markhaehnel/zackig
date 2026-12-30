use redb::{ReadOnlyDatabase, ReadableDatabase, ReadableTable, TableDefinition, TableHandle};
use std::fs;
use zackig::Store;
use zackig_core::{ActionError, AppAction, AppEntry, AppId, Catalog, Config, Receipt, Search};

#[test]
fn private_restart() {
    let profile = tempfile::tempdir().unwrap();
    let data = profile.path().join("data");
    let cache = profile.path().join("cache");
    let studio = AppId("studio".into());
    let code = AppId("code".into());
    let catalog = Catalog::new([(&studio, "Visual Studio"), (&code, "VS Code")].map(
        |(id, name)| AppEntry {
            id: id.clone(),
            name: name.into(),
            can_reveal: true,
        },
    ));
    let mut config = Config::default();
    for query in ["ans", "1 + 2", "today", "history-only"] {
        config.aliases.insert(query.into(), "Visual Studio".into());
    }
    let mut search = Search::new(catalog.clone(), &config);
    let receipt = |id: &AppId| Receipt {
        id: id.clone(),
        action: AppAction::Open,
    };
    {
        let store = Store::open(&data).unwrap();
        assert!(
            search
                .record("unsuccessful", Err(ActionError::Failed), 0)
                .is_err()
        );
        for query in ["ans", "1 + 2", "today"] {
            search.record(query, Ok(receipt(&studio)), 0).unwrap();
        }
        search
            .record(
                "history-only",
                Ok(Receipt {
                    action: AppAction::Reveal,
                    ..receipt(&studio)
                }),
                0,
            )
            .unwrap();
        for (now, id) in [(1, &studio), (2, &studio), (3, &code)] {
            search.record(" ＶＳ ", Ok(receipt(id)), now).unwrap();
            store.queue(search.learning());
        }
        store.flush().unwrap();
    }
    let path = data.join("learning.redb");
    {
        let db = ReadOnlyDatabase::open(&path).unwrap();
        let tx = db.begin_read().unwrap();
        let tables: Vec<_> = tx
            .list_tables()
            .unwrap()
            .map(|t| t.name().to_owned())
            .collect();
        assert_eq!(tables, ["associations_v1", "usage_v1"]);
        let associations = tx
            .open_table(TableDefinition::<&str, (&str, u8, Option<&str>, u8)>::new(
                "associations_v1",
            ))
            .unwrap();
        assert_eq!(associations.iter().unwrap().count(), 1);
        assert_eq!(
            associations.get("vs").unwrap().unwrap().value(),
            ("studio", 2, Some("code"), 1)
        );
        let usage = tx
            .open_table(TableDefinition::<&str, (u64, i64)>::new("usage_v1"))
            .unwrap();
        assert_eq!(usage.iter().unwrap().count(), 2);
        assert_eq!(usage.get("studio").unwrap().unwrap().value(), (2, 2));
        assert_eq!(usage.get("code").unwrap().unwrap().value(), (1, 3));
    }
    fs::create_dir(&cache).unwrap();
    fs::remove_dir_all(&cache).unwrap();
    {
        let store = Store::open(&data).unwrap();
        let reloaded = store.load().unwrap();
        assert_eq!(reloaded.favorite("vs"), Some(&studio));
        let mut restarted = Search::new(catalog, &config);
        restarted.restore_learning(Some(reloaded));
        assert_eq!(restarted.rank("vs", 4)[0], studio);
        config.exclude.push("Visual Studio".into());
        restarted.configure(&config);
        assert_eq!(
            restarted.rank("vs", 4).as_slice(),
            std::slice::from_ref(&code)
        );
        config.exclude.clear();
        restarted.configure(&config);
        restarted.record("vs", Ok(receipt(&code)), 4).unwrap();
        assert_eq!(restarted.rank("vs", 4)[0], code);
        store.queue(restarted.learning());
        store.flush().unwrap();
    }
    assert_eq!(
        Store::open(&data).unwrap().load().unwrap().favorite("vs"),
        Some(&code)
    );
    let damaged = profile.path().join("damaged");
    fs::create_dir(&damaged).unwrap();
    let copy = damaged.join("learning.redb");
    for len in [64, 4096] {
        fs::copy(&path, &copy).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&copy)
            .unwrap()
            .set_len(len)
            .unwrap();
        let bytes = fs::read(&copy).unwrap();
        assert!(Store::open(&damaged).is_err());
        assert_eq!(fs::read(&copy).unwrap(), bytes);
    }
}

#[test]
fn disposable_profile() {
    use zackig::{AppCache, Index};
    let profile = tempfile::tempdir().unwrap();
    let data = profile.path().join("data");
    let cache_dir = profile.path().join("cache");
    let cache = AppCache::new(cache_dir.clone());
    let studio = AppId("studio".into());
    let code = AppId("code".into());
    let catalog = Catalog::new([(&studio, "Visual Studio"), (&code, "VS Code")].map(
        |(id, name)| AppEntry {
            id: id.clone(),
            name: name.into(),
            can_reveal: true,
        },
    ));
    let choose = |index: &mut Index, id: &AppId| {
        index
            .record(
                "vs",
                Ok(Receipt {
                    id: id.clone(),
                    action: AppAction::Open,
                }),
                1,
            )
            .unwrap()
    };
    {
        let mut index = Index::open(&data);
        assert!(cache.preview(&[]).is_none());
        cache.save(&[], &catalog);
        index.publish(1, catalog.clone());
        choose(&mut index, &studio);
        choose(&mut index, &studio);
        choose(&mut index, &code);
        assert_eq!(index.search.rank("vs", 1)[0], studio);
        index.shutdown();
    }
    {
        let mut index = Index::open(&data);
        let (discovery, preview) = cache.preview(&[]).unwrap();
        index.publish(1, preview);
        assert_eq!(index.search.rank("vs", 1)[0], studio);
        assert_eq!(
            discovery.dispatch(&studio, AppAction::Open, false, |_| true),
            Err(ActionError::Unavailable)
        );
        assert!(cache.preview(std::slice::from_ref(&data)).is_none());
        index.publish(2, catalog.clone());
        let file = zackig::ConfigFile::create(profile.path()).unwrap();
        fs::write(file.path(), "[applications]\nexclude = ['Visual Studio']").unwrap();
        index.search.configure(&file.read().unwrap());
        assert_eq!(
            index.search.rank("vs", 1).as_slice(),
            std::slice::from_ref(&code)
        );
        fs::write(file.path(), "").unwrap();
        index.search.configure(&file.read().unwrap());
        choose(&mut index, &code);
        index.shutdown();
    }
    fs::remove_dir_all(&cache_dir).unwrap();
    {
        let mut index = Index::open(&data);
        assert!(cache.preview(&[]).is_none());
        cache.save(&[], &catalog);
        index.publish(1, catalog.clone());
        assert_eq!(index.search.rank("vs", 1)[0], code);
        assert!(cache.preview(&[]).is_some());
        fs::write(cache_dir.join("apps-v1.json"), "invalid").unwrap();
        assert!(cache.preview(&[]).is_none());
        cache.save(&[], &catalog);
        assert!(cache.preview(&[]).is_some());
        index.shutdown();
    }
    fs::write(data.join("learning.redb"), "damaged").unwrap();
    let mut index = Index::open(&data);
    index.publish(1, catalog);
    choose(&mut index, &studio);
    assert!(index.search.learning().favorite("vs").is_none());
    assert_eq!(index.search.rank("vs", 1)[0], code);
    assert_eq!(fs::read(data.join("learning.redb")).unwrap(), b"damaged");
}

fn damaged_app_id(replacement: u8) {
    use zackig_core::{AppRequest, Learning};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("learning.redb");
    let id = AppId("unique-id-visual-studio".into());
    let receipt = Receipt {
        id: id.clone(),
        action: AppAction::Open,
    };
    {
        let store = Store::open(dir.path()).unwrap();
        let mut learned = Learning::default();
        learned.record("vs", &receipt, 1);
        store.queue(std::sync::Arc::new(learned));
        store.flush().unwrap();
    }
    let mut damaged = fs::read(&path).unwrap();
    let offsets: Vec<_> = damaged
        .windows(id.0.len())
        .enumerate()
        .filter_map(|(i, bytes)| (bytes == id.0.as_bytes()).then_some(i))
        .collect();
    // Change all copies consistently so the IDs still match across both tables.
    assert!(offsets.len() >= 2);
    for offset in offsets {
        assert!(offset > 4096);
        damaged[offset] = replacement;
    }
    fs::write(&path, &damaged).unwrap();
    assert!(Store::open(dir.path()).is_err());
    let mut index = zackig::Index::open(dir.path());
    index.publish(
        1,
        Catalog::new([AppEntry {
            id: id.clone(),
            name: "Visual Studio".into(),
            can_reveal: true,
        }]),
    );
    assert_eq!(
        index.search.rank("vs", 2).as_slice(),
        std::slice::from_ref(&id)
    );
    let request = AppRequest::new(&index.search, &id, AppAction::Open).unwrap();
    let result = request.dispatch(|_, _| Ok(receipt));
    index.record("vs", result, 2).unwrap();
    assert!(index.search.learning().favorite("vs").is_none());
    index.shutdown();
    assert_eq!(fs::read(path).unwrap(), damaged);
}

#[test]
fn damaged_app_id_invalid_utf8() {
    damaged_app_id(0xff);
}

#[test]
fn damaged_app_id_valid_utf8() {
    damaged_app_id(b'u' ^ 1);
}

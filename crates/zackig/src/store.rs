use redb::{Database, ReadOnlyDatabase, ReadableDatabase, ReadableTable, TableDefinition};
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex, mpsc},
    thread,
};
use zackig_core::{AppId, Learning};

type Association = (&'static str, u8, Option<&'static str>, u8);
const ASSOCIATIONS: TableDefinition<&str, Association> = TableDefinition::new("associations_v1");
const USAGE: TableDefinition<&str, (u64, i64)> = TableDefinition::new("usage_v1");

// Do not expose paths or user input in diagnostics.
#[derive(Debug)]
pub struct StoreError;

type Result<T> = std::result::Result<T, StoreError>;
fn unavailable<T>(_: T) -> StoreError {
    StoreError
}

fn read(db: &impl ReadableDatabase) -> Result<Learning> {
    let tx = db.begin_read().map_err(unavailable)?;
    let mut usage = Vec::new();
    for row in tx
        .open_table(USAGE)
        .map_err(unavailable)?
        .iter()
        .map_err(unavailable)?
    {
        let (id, value) = row.map_err(unavailable)?;
        let (count, time) = value.value();
        usage.push((AppId(id.value().into()), count, time));
    }
    let mut associations = Vec::new();
    for row in tx
        .open_table(ASSOCIATIONS)
        .map_err(unavailable)?
        .iter()
        .map_err(unavailable)?
    {
        let (key, value) = row.map_err(unavailable)?;
        let (id, confidence, challenger, streak) = value.value();
        associations.push((
            key.value().to_owned(),
            AppId(id.into()),
            confidence,
            challenger.map(|s| AppId(s.into())),
            streak,
        ));
    }
    Learning::restore(usage, associations).ok_or(StoreError)
}

fn write(db: &Database, snapshot: &Learning) -> std::result::Result<(), redb::Error> {
    let mut tx = db.begin_write()?;
    tx.set_quick_repair(true);
    {
        let mut associations = tx.open_table(ASSOCIATIONS)?;
        let mut usage = tx.open_table(USAGE)?;
        associations.retain(|key, _| snapshot.favorite(key).is_some())?;
        for (key, id, confidence, challenger, streak) in snapshot.associations() {
            let value = (
                id.0.as_str(),
                confidence,
                challenger.map(|id| id.0.as_str()),
                streak,
            );
            if associations.get(key)?.is_none_or(|v| v.value() != value) {
                associations.insert(key, value)?;
            }
        }
        let stats: std::collections::BTreeMap<_, _> = snapshot
            .statistics()
            .map(|(id, n, t)| (id.0.as_str(), (n, t)))
            .collect();
        usage.retain(|key, _| stats.contains_key(key))?;
        for (id, value) in stats {
            if usage.get(id)?.is_none_or(|v| v.value() != value) {
                usage.insert(id, value)?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

enum Work {
    Save,
    Flush(mpsc::Sender<()>),
    Stop,
}

pub struct Store {
    db: Arc<Database>,
    pending: Arc<Mutex<Option<Arc<Learning>>>>,
    tx: mpsc::Sender<Work>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        fs::create_dir_all(root).map_err(unavailable)?;
        let path = root.join("learning.redb");
        let db = if path.try_exists().map_err(unavailable)? {
            // Validate both tables without permitting recovery writes to damaged data.
            read(&ReadOnlyDatabase::open(&path).map_err(unavailable)?)?;
            Database::builder()
                .set_repair_callback(|session| session.abort())
                .open(path)
                .map_err(unavailable)?
        } else {
            let file = fs::File::options()
                .create_new(true)
                .read(true)
                .write(true)
                .open(path)
                .map_err(unavailable)?;
            let db = Database::builder().create_file(file).map_err(unavailable)?;
            write(&db, &Learning::default()).map_err(unavailable)?;
            db
        };
        let db = Arc::new(db);
        let pending = Arc::new(Mutex::new(None::<Arc<Learning>>));
        let (tx, rx) = mpsc::channel();
        let latest = pending.clone();
        let writer = db.clone();
        let worker = thread::Builder::new()
            .name("learning".into())
            .spawn(move || {
                while let Ok(work) = rx.recv() {
                    match work {
                        Work::Save => {
                            let snapshot = latest.lock().unwrap().take().unwrap();
                            if write(&writer, &snapshot).is_err() {
                                eprintln!("Cannot save app preferences. Learning disabled.");
                                break;
                            }
                        }
                        Work::Flush(done) => {
                            let _ = done.send(());
                        }
                        Work::Stop => break,
                    }
                }
            })
            .map_err(unavailable)?;
        Ok(Self {
            db,
            pending,
            tx,
            worker: Some(worker),
        })
    }

    pub fn load(&self) -> Result<Learning> {
        self.flush()?;
        read(self.db.as_ref())
    }

    pub fn queue(&self, snapshot: Arc<Learning>) {
        let mut pending = self.pending.lock().unwrap();
        if pending.replace(snapshot).is_none() {
            let _ = self.tx.send(Work::Save);
        }
    }

    pub fn flush(&self) -> Result<()> {
        let (done, rx) = mpsc::channel();
        self.tx.send(Work::Flush(done)).map_err(unavailable)?;
        rx.recv().map_err(unavailable)
    }

    pub(crate) fn failed(&self) -> bool {
        self.worker.as_ref().unwrap().is_finished()
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let _ = self.tx.send(Work::Stop);
        let _ = self.worker.take().unwrap().join();
    }
}

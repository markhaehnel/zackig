#[cfg(windows)]
mod classic;
mod licenses;
mod panel;
mod panel_style;

pub use panel::Panel;
mod lifecycle;
pub use lifecycle::{start, start_resident};
mod index;
pub use index::{AppCache, Index};
mod config_file;
mod result_row;
pub use config_file::{ConfigFile, Reloads, Runtime, SettingsBackend};
mod store;
pub use store::{Store, StoreError};

mod rates;
mod worker;
pub use rates::{
    FeedError, Frankfurter, Https, RateCache, RateSource, Refresh, RefreshAction, Transport,
    fetch_once,
};

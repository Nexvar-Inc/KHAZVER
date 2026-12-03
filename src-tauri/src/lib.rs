pub mod model;
mod native;
mod picker;
mod store;
mod sync;

pub use store::{Error, Owner, ProjectDetail, Result, Settings, Store};

pub(crate) const APP_NAME: &str = "KHAZ'VER";
pub(crate) const BACKUP_NAME: &str = "KHAZVER";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    native::run();
}

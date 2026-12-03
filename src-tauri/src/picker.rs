use crate::{Error, Result};
use std::path::Path;
use tauri::AppHandle;
use tauri_plugin_dialog::FilePath;

pub(crate) fn input<T>(
    _app: &AppHandle,
    selected: Option<FilePath>,
    _max: u64,
    use_file: impl FnOnce(&Path) -> Result<T>,
) -> Result<Option<T>> {
    let Some(selected) = selected else {
        return Ok(None);
    };
    match selected {
        FilePath::Path(path) => use_file(&path).map(Some),
        #[cfg(target_os = "android")]
        FilePath::Url(uri) if uri.scheme() == "content" => {
            android::read(_app, uri, _max, use_file).map(Some)
        }
        other => use_file(&path(other)?).map(Some),
    }
}

pub(crate) fn output(
    _app: &AppHandle,
    selected: Option<FilePath>,
    write_file: impl FnOnce(&Path) -> Result<()>,
) -> Result<Option<String>> {
    let Some(selected) = selected else {
        return Ok(None);
    };
    let name = selected.to_string();
    match selected {
        FilePath::Path(path) => write_file(&path)?,
        #[cfg(target_os = "android")]
        FilePath::Url(uri) if uri.scheme() == "content" => android::write(_app, uri, write_file)?,
        other => write_file(&path(other)?)?,
    }
    Ok(Some(name))
}

pub(crate) fn path(path: FilePath) -> Result<std::path::PathBuf> {
    path.into_path()
        .map_err(|_| Error::Invalid("Выберите локальный файл.".into()))
}

#[cfg(target_os = "android")]
pub(crate) use android::{plugin, scan};

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use serde::Deserialize;
    use std::{
        fs::File,
        io::{self, Read},
        path::PathBuf,
    };
    use tauri::{
        Manager, Wry,
        plugin::{Builder, PluginHandle, TauriPlugin},
    };
    use tauri_plugin_fs::{FsExt, OpenOptions};

    struct Tools(PluginHandle<Wry>);

    #[derive(Deserialize)]
    struct Name {
        name: String,
    }

    #[derive(Deserialize)]
    struct Scan {
        code: Option<String>,
    }

    pub(crate) fn plugin() -> TauriPlugin<Wry> {
        Builder::new("nexus-mobile")
            .setup(|app, api| {
                let handle = api.register_android_plugin("com.nexus.workspace", "LocalTools")?;
                app.manage(Tools(handle));
                Ok(())
            })
            .build()
    }

    pub(crate) fn scan(app: &AppHandle) -> Result<Option<String>> {
        let reply: Scan = app
            .state::<Tools>()
            .0
            .run_mobile_plugin("scanCode", ())
            .map_err(native)?;
        Ok(reply.code)
    }

    fn temporary(app: &AppHandle) -> Result<tempfile::TempDir> {
        let cache = app.path().app_cache_dir().map_err(native)?;
        std::fs::create_dir_all(&cache)?;
        Ok(tempfile::tempdir_in(cache)?)
    }

    fn native(error: impl std::fmt::Display) -> Error {
        Error::Invalid(error.to_string())
    }

    pub(crate) fn read<T>(
        app: &AppHandle,
        uri: url::Url,
        max: u64,
        take: impl FnOnce(&Path) -> Result<T>,
    ) -> Result<T> {
        let reply: Name = app
            .state::<Tools>()
            .0
            .run_mobile_plugin("displayName", serde_json::json!({ "uri": uri.as_str() }))
            .map_err(native)?;
        let name: String = reply
            .name
            .chars()
            .map(|c| {
                if c.is_control() || ['/', '\\'].contains(&c) {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        if name.is_empty() || name == "." || name == ".." || name.len() > 240 {
            return Err(native("Имя выбранного файла не поддерживается."));
        }
        let stage = temporary(app)?;
        let local: PathBuf = stage.path().join(name);
        let source = app
            .fs()
            .open(FilePath::Url(uri), OpenOptions::new().read(true).clone())?;
        if io::copy(&mut source.take(max + 1), &mut File::create(&local)?)? > max {
            return Err(native("Выбранный файл превышает допустимый размер."));
        }
        take(&local)
    }

    pub(crate) fn write(
        app: &AppHandle,
        uri: url::Url,
        fill: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        let stage = temporary(app)?;
        let local = stage.path().join("export");
        fill(&local)?;
        let mut target = app.fs().open(
            FilePath::Url(uri),
            OpenOptions::new().write(true).truncate(true).clone(),
        )?;
        io::copy(&mut File::open(local)?, &mut target)?;
        Ok(())
    }
}

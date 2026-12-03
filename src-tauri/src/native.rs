use crate::{
    APP_NAME, BACKUP_NAME, Error, Owner, Result, Store,
    model::*,
    picker,
    sync::{Confirmation, Sync},
};
#[cfg(desktop)]
use crate::sync::ListenOn;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::PathBuf, time::Duration};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
#[cfg(desktop)]
use tauri::{
    WindowEvent,
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
#[cfg(desktop)]
use tauri_plugin_autostart::ManagerExt as AutostartExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

#[derive(Deserialize)]
#[serde(
    tag = "operation",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Request {
    Dashboard,
    Documents {
        kind: String,
        state: String,
        query: String,
    },
    Document {
        id: i64,
    },
    CreateDocument {
        kind: String,
        fields: DocumentInput,
    },
    SaveDocument {
        id: i64,
        revision: i64,
        fields: DocumentInput,
    },
    DocumentState {
        id: i64,
        state: String,
    },
    History {
        id: i64,
    },
    RestoreVersion {
        id: i64,
        version: i64,
    },
    Projects {
        archived: bool,
    },
    Project {
        id: i64,
    },
    SaveProject {
        id: Option<i64>,
        fields: ProjectInput,
    },
    ArchiveProject {
        id: i64,
        archived: bool,
    },
    SaveStage {
        project: i64,
        stage: Option<i64>,
        title: String,
    },
    DeleteStage {
        project: i64,
        stage: i64,
    },
    SaveTask {
        id: Option<i64>,
        fields: TaskInput,
    },
    DeleteTask {
        project: i64,
        id: i64,
    },
    LinkNote {
        project: i64,
        document: i64,
        linked: bool,
    },
    Ideas {
        archived: bool,
    },
    SaveIdea {
        id: Option<i64>,
        fields: IdeaInput,
    },
    ArchiveIdea {
        id: i64,
        archived: bool,
    },
    ConvertIdea {
        id: i64,
    },
    Reminders {
        archived: bool,
    },
    SaveReminder {
        id: Option<i64>,
        fields: ReminderInput,
    },
    ArchiveReminder {
        id: i64,
        archived: bool,
    },
    Alerts,
    ResolveAlert {
        id: i64,
        snooze_minutes: Option<i64>,
    },
    Attachments {
        owner: Owner,
    },
    AddAttachment {
        owner: Owner,
    },
    SaveAttachment {
        id: i64,
    },
    RemoveAttachment {
        id: i64,
    },
    ImageData {
        document: i64,
        id: i64,
    },
    ExportDocument {
        id: i64,
        json: bool,
    },
    ImportDocument {
        kind: String,
    },
    Backup,
    Restore,
    Settings,
    CloseToTray {
        enabled: bool,
    },
    Autostart {
        enabled: bool,
    },
    MoveData,
    RevealData,
    OpenLink {
        url: String,
    },
    TestNotification,
    SyncStatus,
    SyncNetworks,
    SyncStart {
        address: std::net::Ipv4Addr,
    },
    SyncInternetStart {
        public_url: Option<String>,
        local_address: Option<std::net::Ipv4Addr>,
    },
    SyncStop,
    SyncReset,
    SyncCode,
    SyncPair {
        code: String,
    },
    SyncForget,
    SyncRun {
        confirm: Option<Confirmation>,
    },
    SyncScan,
    SyncReady {
        ready: bool,
    },
    FinishClose {
        exit: bool,
    },
}

fn response<T: Serialize>(result: Result<T>) -> Result<Value> {
    Ok(serde_json::to_value(result?)?)
}

#[tauri::command]
async fn workspace(
    app: AppHandle,
    window: WebviewWindow,
    request: Request,
) -> std::result::Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || dispatch(&app, &window, request))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

fn dispatch(app: &AppHandle, window: &WebviewWindow, request: Request) -> Result<Value> {
    let store = app.state::<Store>();
    let sync = app.state::<Sync>();
    let dialog = || {
        let builder = app.dialog().file();
        #[cfg(desktop)]
        let builder = builder.set_parent(window);
        builder
    };
    match request {
        Request::Dashboard => response(store.dashboard()),
        Request::Documents { kind, state, query } => {
            response(store.documents(&kind, &state, &query))
        }
        Request::Document { id } => response(store.document(id)),
        Request::CreateDocument { kind, fields } => response(store.create_document(&kind, fields)),
        Request::SaveDocument {
            id,
            revision,
            fields,
        } => response(store.save_document(id, revision, fields)),
        Request::DocumentState { id, state } => response(store.document_state(id, &state)),
        Request::History { id } => response(store.document_history(id)),
        Request::RestoreVersion { id, version } => {
            response(store.restore_document_version(id, version))
        }
        Request::Projects { archived } => response(store.projects(archived)),
        Request::Project { id } => response(store.project_detail(id)),
        Request::SaveProject { id, fields } => response(store.save_project(id, fields)),
        Request::ArchiveProject { id, archived } => response(store.archive_project(id, archived)),
        Request::SaveStage {
            project,
            stage,
            title,
        } => response(store.save_stage(project, stage, &title)),
        Request::DeleteStage { project, stage } => response(store.delete_stage(project, stage)),
        Request::SaveTask { id, fields } => response(store.save_task(id, fields)),
        Request::DeleteTask { project, id } => response(store.delete_task(project, id)),
        Request::LinkNote {
            project,
            document,
            linked,
        } => response(store.link_project_note(project, document, linked)),
        Request::Ideas { archived } => response(store.ideas(archived)),
        Request::SaveIdea { id, fields } => response(store.save_idea(id, fields)),
        Request::ArchiveIdea { id, archived } => response(store.archive_idea(id, archived)),
        Request::ConvertIdea { id } => response(store.convert_idea(id)),
        Request::Reminders { archived } => response(store.reminders(archived)),
        Request::SaveReminder { id, fields } => response(store.save_reminder(id, fields)),
        Request::ArchiveReminder { id, archived } => response(store.archive_reminder(id, archived)),
        Request::Alerts => response(store.alerts()),
        Request::ResolveAlert { id, snooze_minutes } => {
            response(store.resolve_alert(id, snooze_minutes))
        }
        Request::Attachments { owner } => response(store.attachments(owner)),
        Request::RemoveAttachment { id } => response(store.remove_attachment(id)),
        Request::ImageData { document, id } => response(store.image_data(document, id)),
        Request::AddAttachment { owner } => response(picker::input(
            app,
            dialog().set_title("Прикрепить файл").blocking_pick_file(),
            256 * 1024 * 1024,
            |path| store.add_attachment(owner, path),
        )),
        Request::SaveAttachment { id } => {
            let item = store.attachment(id)?;
            response(picker::output(
                app,
                dialog()
                    .set_title("Сохранить вложение")
                    .set_file_name(&item.name)
                    .blocking_save_file(),
                |path| store.save_attachment_as(id, path),
            ))
        }
        Request::ExportDocument { id, json } => {
            let doc = store.document(id)?;
            let stem: String = doc
                .fields
                .title
                .chars()
                .take(80)
                .map(|c| {
                    if "<>:\"/\\|?*".contains(c) || c.is_control() {
                        '_'
                    } else {
                        c
                    }
                })
                .collect();
            let extension = if json { "json" } else { "md" };
            response(picker::output(
                app,
                dialog()
                    .set_title("Экспорт документа")
                    .set_file_name(format!("{stem}.{extension}"))
                    .add_filter(if json { "KHAZ'VER JSON" } else { "Markdown" }, &[extension])
                    .blocking_save_file(),
                |path| store.export_document(id, json, path),
            ))
        }
        Request::ImportDocument { kind } => response(picker::input(
            app,
            dialog()
                .set_title("Импорт документа")
                .add_filter("Markdown и KHAZ'VER JSON", &["md", "markdown", "json"])
                .blocking_pick_file(),
            96 * 1024 * 1024,
            |path| store.import_document(&kind, path),
        )),
        Request::Backup => {
            let title = format!(
                "{BACKUP_NAME}-{}.zip",
                chrono::Local::now().format("%Y-%m-%d_%H-%M-%S")
            );
            response(picker::output(
                app,
                dialog()
                    .set_title("Сохранить резервную копию")
                    .set_file_name(title)
                    .add_filter("Резервная копия KHAZ'VER", &["zip"])
                    .blocking_save_file(),
                |path| store.backup(path),
            ))
        }
        Request::Restore => {
            let selected = dialog()
                .set_title("Восстановить рабочие данные")
                .add_filter("Резервная копия KHAZ'VER", &["zip"])
                .blocking_pick_file();
            let name = selected.as_ref().map(ToString::to_string);
            picker::input(app, selected, 24 * 1024 * 1024 * 1024, |path| {
                store.restore(path)
            })?;
            Ok(json!(name))
        }
        Request::Settings => {
            let mut value = serde_json::to_value(store.settings()?)?;
            #[cfg(desktop)]
            let autostart = app.autolaunch().is_enabled().map_err(native_error)?;
            #[cfg(mobile)]
            let autostart = false;
            value["autostart"] = json!(autostart);
            Ok(value)
        }
        Request::CloseToTray { enabled } => response(store.set_close_to_tray(enabled)),
        #[cfg(desktop)]
        Request::Autostart { enabled } => {
            let launcher = app.autolaunch();
            if enabled {
                launcher.enable()
            } else {
                launcher.disable()
            }
            .map_err(native_error)?;
            Ok(Value::Null)
        }
        #[cfg(desktop)]
        Request::MoveData => {
            let path = dialog()
                .set_title("Выбрать папку пользовательских данных")
                .blocking_pick_folder()
                .map(picker::path)
                .transpose()?;
            if let Some(path) = &path {
                store.move_data(path)?;
            }
            Ok(json!(path))
        }
        #[cfg(desktop)]
        Request::RevealData => {
            open::that_detached(store.settings()?.active_folder)?;
            Ok(Value::Null)
        }
        Request::OpenLink { url } => {
            let address =
                url::Url::parse(&url).map_err(|_| Error::Invalid("Некорректная ссылка.".into()))?;
            if !matches!(address.scheme(), "http" | "https") || address.host().is_none() {
                return Err(Error::Invalid("Поддерживаются ссылки HTTP и HTTPS.".into()));
            }
            app.opener()
                .open_url(address.as_str(), None::<&str>)
                .map_err(native_error)?;
            Ok(Value::Null)
        }
        Request::TestNotification => {
            #[cfg(mobile)]
            if app
                .notification()
                .request_permission()
                .map_err(native_error)?
                != tauri::plugin::PermissionState::Granted
            {
                return Err(native_error("В Android выключены уведомления KHAZ'VER."));
            }
            app.notification()
                .builder()
                .title(APP_NAME)
                .body("Проверка системных уведомлений")
                .show()
                .map_err(native_error)?;
            Ok(Value::Null)
        }
        Request::SyncStatus => response(sync.status(&store)),
        #[cfg(desktop)]
        Request::SyncNetworks => response(crate::sync::private_networks()),
        #[cfg(desktop)]
        Request::SyncStart { address } => response(sync.start(app, ListenOn::Local(address))),
        #[cfg(desktop)]
        Request::SyncInternetStart { public_url, local_address } => {
            response(sync.start(app, ListenOn::Internet { public_url, local_address }))
        }
        #[cfg(desktop)]
        Request::SyncStop => response(sync.stop()),
        #[cfg(desktop)]
        Request::SyncReset => response(sync.reset()),
        #[cfg(desktop)]
        Request::SyncCode => response(sync.code()),
        Request::SyncPair { code } => response(sync.set_pair(&code)),
        Request::SyncForget => response(sync.forget()),
        Request::SyncRun { confirm } => response(sync.run_client(&store, confirm)),
        Request::SyncReady { ready } => {
            sync.set_ready(ready);
            Ok(Value::Null)
        }
        #[cfg(target_os = "android")]
        Request::SyncScan => response(picker::scan(app)),
        #[cfg(not(target_os = "android"))]
        Request::SyncScan => Err(native_error("Сканирование доступно в KHAZ'VER на Android.")),
        #[cfg(mobile)]
        Request::Autostart { .. }
        | Request::MoveData
        | Request::RevealData
        | Request::SyncNetworks
        | Request::SyncStart { .. }
        | Request::SyncInternetStart { .. }
        | Request::SyncStop
        | Request::SyncReset
        | Request::SyncCode
        | Request::FinishClose { .. } => Err(native_error("Действие доступно в KHAZ'VER на Windows.")),
        #[cfg(desktop)]
        Request::FinishClose { exit } => {
            if exit || !store.settings()?.close_to_tray {
                app.exit(0);
            } else {
                window.hide().map_err(native_error)?;
            }
            Ok(Value::Null)
        }
    }
}

fn native_error(error: impl std::fmt::Display) -> Error {
    Error::Invalid(error.to_string())
}

#[cfg(desktop)]
fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg(desktop)]
fn request_close(app: &AppHandle, exit: bool) {
    let _ = app.emit_to("main", "nexus-close", exit);
}

fn scheduler(app: AppHandle) {
    std::thread::Builder::new()
        .name("nexus-reminders".into())
        .spawn(move || {
            loop {
                let store = app.state::<Store>();
                let now = chrono::Utc::now().timestamp_millis();
                if let Ok(pending) = store.due_alerts(now) {
                    let changed = !pending.is_empty();
                    for item in pending {
                        #[cfg(mobile)]
                        if !matches!(
                            app.notification().permission_state(),
                            Ok(tauri::plugin::PermissionState::Granted)
                        ) {
                            break;
                        }
                        let description = if item.body.trim().is_empty() {
                            "Откройте раздел «Напоминания» в KHAZ'VER.".into()
                        } else {
                            item.body.chars().take(220).collect::<String>()
                        };
                        if app
                            .notification()
                            .builder()
                            .title(&item.title)
                            .body(description)
                            .show()
                            .is_ok()
                        {
                            let _ = store.mark_alert_sent(item.id, item.notify_at, now);
                        }
                    }
                    if changed {
                        let _ = app.emit_to("main", "nexus-reminders", ());
                    }
                }
                std::thread::sleep(Duration::from_secs(4));
            }
        })
        .expect("could not start reminder scheduler");
}

pub fn run() {
    let app = tauri::Builder::default();
    #[cfg(desktop)]
    let autostart = tauri_plugin_autostart::Builder::new().args(["--hidden"]);
    #[cfg(windows)]
    // Keep the existing Windows Run registry entry name.
    let autostart = autostart.app_name("NEXUS");
    #[cfg(desktop)]
    let app = app
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_main(app)
        }))
        .plugin(autostart.build())
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                request_close(window.app_handle(), false);
            }
        });
    #[cfg(target_os = "android")]
    let app = app.plugin(picker::plugin());
    app.plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let config = std::env::var_os("NEXUS_CONFIG_DIR")
                .map(PathBuf::from)
                .unwrap_or(app.path().app_local_data_dir()?);
            let store = match Store::open(&config) {
                Ok(store) => store,
                Err(err) => {
                    let _ = std::fs::write(config.join("startup-error.log"), err.to_string());
                    return Err(err.into());
                }
            };
            app.manage(store);
            app.manage(Sync::new(config));
            #[cfg(desktop)]
            setup_tray(app)?;
            scheduler(app.handle().clone());
            #[cfg(desktop)]
            if !std::env::args().any(|arg| arg == "--hidden") {
                show_main(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![workspace])
        .run(tauri::generate_context!())
        .expect("could not start KHAZ'VER");
}

#[cfg(desktop)]
fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Открыть KHAZ'VER", true, None::<&str>)?;
    let reminders = MenuItem::with_id(app, "reminders", "Напоминания", true, None::<&str>)?;
    let exit = MenuItem::with_id(app, "exit", "Выйти", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &reminders, &exit])?;
    TrayIconBuilder::with_id("nexus")
        .icon(Image::from_bytes(include_bytes!(
            "../../assets/brand/generated/tray-icon.ico"
        ))?)
        .tooltip(APP_NAME)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main(app),
            "reminders" => {
                show_main(app);
                let _ = app.emit_to("main", "nexus-navigate", "reminders");
            }
            "exit" => request_close(app, true),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

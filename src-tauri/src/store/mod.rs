mod documents;
mod files;
mod projects;
mod reminders;
pub(crate) mod sync_data;

pub use files::Owner;
pub use projects::ProjectDetail;

use crate::model::*;
use rusqlite::{Connection, Params, Row, params};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::Duration,
};
use tempfile::NamedTempFile;
use thiserror::Error;
use uuid::Uuid;

pub const SCHEMA_VERSION: i64 = 3;
const DB_NAME: &str = "nexus.sqlite";
const FILES: &str = "attachments";
const PRIORITIES: &[&str] = &["low", "normal", "high", "urgent"];

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("Ошибка базы данных: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("Ошибка работы с файлом: {0}")]
    Io(#[from] std::io::Error),
    #[error("Ошибка формата JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Ошибка формата резервной копии: {0}")]
    Zip(#[from] zip::result::ZipError),
}

pub type Result<T> = std::result::Result<T, Error>;

fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Boot {
    base: PathBuf,
    generation: String,
    close_to_tray: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub data_dir: PathBuf,
    pub active_folder: PathBuf,
    pub close_to_tray: bool,
    pub schema_version: i64,
    pub mobile: bool,
}

struct Workspace {
    boot: Boot,
    root: PathBuf,
    db: Connection,
}

pub struct Store {
    config: PathBuf,
    current: Mutex<Workspace>,
}

impl Store {
    pub fn open(config_dir: impl AsRef<Path>) -> Result<Self> {
        let config_dir = config_dir.as_ref();
        fs::create_dir_all(config_dir)?;
        let config = config_dir.join("workspace.json");
        let mut fresh = false;
        let boot = match fs::read(&config) {
            Ok(bytes) => serde_json::from_slice::<Boot>(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fresh = true;
                Boot {
                    base: config_dir.join("data"),
                    generation: new_generation(),
                    close_to_tray: true,
                }
            }
            Err(error) => return Err(error.into()),
        };
        if !valid_generation(&boot.generation) {
            return Err(invalid(
                "В настройках указан неверный каталог рабочей базы.",
            ));
        }
        let root = boot.base.join(&boot.generation);
        if fresh {
            fs::create_dir_all(root.join(FILES))?;
        } else if !root.join(DB_NAME).is_file() {
            return Err(invalid(format!(
                "Рабочая база отсутствует в {}",
                root.display()
            )));
        }
        let db = open_db(&root.join(DB_NAME))?;
        if fresh {
            write_json(&config, &boot)?;
        }
        Ok(Self {
            config,
            current: Mutex::new(Workspace { boot, root, db }),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Workspace>> {
        self.current
            .lock()
            .map_err(|_| invalid("Состояние хранилища недоступно. Перезапустите KHAZ'VER."))
    }

    pub fn settings(&self) -> Result<Settings> {
        let current = self.lock()?;
        Ok(Settings {
            data_dir: current.boot.base.clone(),
            active_folder: current.root.clone(),
            close_to_tray: current.boot.close_to_tray,
            schema_version: SCHEMA_VERSION,
            mobile: cfg!(mobile),
        })
    }

    pub fn set_close_to_tray(&self, enabled: bool) -> Result<()> {
        let mut current = self.lock()?;
        let mut boot = current.boot.clone();
        boot.close_to_tray = enabled;
        write_json(&self.config, &boot)?;
        current.boot = boot;
        Ok(())
    }

    pub fn dashboard(&self) -> Result<Dashboard> {
        let current = self.lock()?;
        let db = &current.db;
        let now = now_ms();
        let overdue_sql = "FROM tasks t JOIN projects p ON p.id=t.project_id
          WHERE p.archived=0 AND t.status<>'done' AND t.due_at < ?1";
        Ok(Dashboard {
            active_projects: db.query_row(
                "SELECT count(*) FROM projects WHERE archived=0 AND status='active'",
                [],
                |r| r.get(0),
            )?,
            notes: db.query_row(
                "SELECT count(*) FROM documents WHERE kind='note' AND state='active'",
                [],
                |r| r.get(0),
            )?,
            upcoming_count: db.query_row(
                "SELECT count(*) FROM reminders WHERE archived=0 AND next_at IS NOT NULL",
                [],
                |r| r.get(0),
            )?,
            overdue_count: db.query_row(&format!("SELECT count(*) {overdue_sql}"), [now], |r| {
                r.get(0)
            })?,
            upcoming: upcoming(db, 4)?,
            overdue: rows(
                db,
                &format!(
                    "SELECT t.id,t.title,t.due_at,t.project_id,p.title project_title
                    {overdue_sql} ORDER BY t.due_at LIMIT 4"
                ),
                [now],
                due_task,
            )?,
            activity: rows(
                db,
                "SELECT * FROM journal ORDER BY at DESC,id DESC LIMIT 6",
                [],
                activity,
            )?,
            new_ideas: rows(
                db,
                "SELECT * FROM ideas WHERE archived=0 ORDER BY created_at DESC,id DESC LIMIT 4",
                [],
                idea,
            )?,
        })
    }

    pub fn upcoming_reminders(&self, limit: u32) -> Result<Vec<Reminder>> {
        upcoming(&self.lock()?.db, limit.min(1000))
    }

    pub fn upcoming_deadlines(&self, limit: u32) -> Result<Vec<DueTask>> {
        rows(
            &self.lock()?.db,
            "SELECT t.id,t.title,t.due_at,t.project_id,p.title project_title
             FROM tasks t JOIN projects p ON p.id=t.project_id
             WHERE p.archived=0 AND t.status<>'done' AND t.due_at IS NOT NULL
             ORDER BY t.due_at LIMIT ?1",
            [limit.min(1000)],
            due_task,
        )
    }
}

fn upcoming(db: &Connection, limit: u32) -> Result<Vec<Reminder>> {
    rows(
        db,
        "SELECT * FROM reminders WHERE archived=0 AND next_at IS NOT NULL
              ORDER BY next_at LIMIT ?1",
        [limit],
        reminder,
    )
}

fn valid_generation(name: &str) -> bool {
    name.strip_prefix("workspace-").is_some_and(valid_key)
}

fn valid_key(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|c| c.is_ascii_hexdigit())
}

fn new_generation() -> String {
    format!("workspace-{}", Uuid::new_v4().simple())
}

fn open_db(path: &Path) -> Result<Connection> {
    let mut db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;")?;
    let current: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if !(0..=SCHEMA_VERSION).contains(&current) {
        return Err(invalid("Эта база создана более новой версией KHAZ'VER."));
    }
    let migrations = [
        include_str!("../schema/001.sql"),
        include_str!("../schema/002.sql"),
        include_str!("../schema/003.sql"),
    ];
    for (index, sql) in migrations.iter().enumerate().skip(current as usize) {
        let tx = db.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", index as i64 + 1)?;
        tx.commit()?;
    }
    Ok(db)
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn new_id(db: &Connection, table: &str) -> Result<i64> {
    let sql = format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id=?1)");
    loop {
        const RANGE: u128 = 1 << 52;
        let id = ((Uuid::new_v4().as_u128() & (RANGE - 1)) | RANGE) as i64;
        if !db.query_row(&sql, [id], |r| r.get::<_, bool>(0))? {
            return Ok(id);
        }
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| invalid("У файла отсутствует каталог."))?;
    let mut file = NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.write_all(b"\n")?;
    commit_file(file, path)
}

fn commit_file(file: NamedTempFile, path: &Path) -> Result<()> {
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn rows<T>(
    db: &Connection,
    sql: &str,
    args: impl Params,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut stmt = db.prepare(sql)?;
    Ok(stmt
        .query_map(args, map)?
        .collect::<rusqlite::Result<_>>()?)
}

fn title(value: &str) -> Result<&str> {
    let value = checked_text(value.trim(), 240, "Название")?;
    if value.is_empty() {
        return Err(invalid("Введите название."));
    }
    Ok(value)
}

fn checked_text<'a>(value: &'a str, max: usize, field: &str) -> Result<&'a str> {
    if value.len() > max || value.contains('\0') {
        return Err(invalid(format!(
            "Поле «{field}» содержит слишком длинный или некорректный текст."
        )));
    }
    Ok(value)
}

fn choice(value: &str, choices: &[&str]) -> Result<()> {
    if choices.contains(&value) {
        Ok(())
    } else {
        Err(invalid("Указано недопустимое значение."))
    }
}

fn record(
    db: &Connection,
    entity: &str,
    id: i64,
    title: &str,
    action: &str,
    at: i64,
) -> Result<()> {
    db.execute(
        "INSERT INTO journal(id,entity,entity_id,title,action,at) VALUES (?1,?2,?3,?4,?5,?6)",
        params![new_id(db, "journal")?, entity, id, title, action, at],
    )?;
    Ok(())
}

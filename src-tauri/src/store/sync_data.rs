use super::*;
use rusqlite::{OptionalExtension, params_from_iter, types::Value as Sql};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::copy,
};

struct Table {
    sql: &'static str,
    columns: &'static str,
    keys: usize,
    label: &'static str,
}

const TABLES: &[Table] = &[
    Table {
        sql: "documents",
        columns: "id,kind,title,body,category,tags,favorite,pinned,color,state,revision,created_at,updated_at",
        keys: 1,
        label: "Документ",
    },
    Table {
        sql: "projects",
        columns: "id,number,parent_id,title,body,status,priority,due_at,archived,created_at,updated_at",
        keys: 1,
        label: "Проект",
    },
    Table {
        sql: "stages",
        columns: "id,project_id,title,created_at",
        keys: 1,
        label: "Этап",
    },
    Table {
        sql: "tasks",
        columns: "id,project_id,parent_id,stage_id,title,body,status,priority,due_at,created_at,updated_at",
        keys: 1,
        label: "Задача",
    },
    Table {
        sql: "task_dependencies",
        columns: "task_id,prerequisite_id",
        keys: 2,
        label: "Зависимость задачи",
    },
    Table {
        sql: "project_notes",
        columns: "project_id,document_id",
        keys: 2,
        label: "Связь с документом",
    },
    Table {
        sql: "ideas",
        columns: "id,title,body,category,priority,project_id,converted_project_id,archived,created_at,updated_at",
        keys: 1,
        label: "Идея",
    },
    // Delivery, snooze and the computed next occurrence belong to each OS.
    Table {
        sql: "reminders",
        columns: "id,title,body,priority,anchor_at,repeat,interval_minutes,document_id,project_id,archived,created_at,updated_at",
        keys: 1,
        label: "Напоминание",
    },
    Table {
        sql: "attachments",
        columns: "id,document_id,project_id,file_key,name,size,created_at",
        keys: 1,
        label: "Вложение",
    },
    Table {
        sql: "document_history",
        columns: "id,document_id,snapshot,changed_at",
        keys: 1,
        label: "Версия документа",
    },
    Table {
        sql: "journal",
        columns: "id,entity,entity_id,title,action,at",
        keys: 1,
        label: "Журнал",
    },
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
enum Cell {
    Null,
    Integer(i64),
    Text(String),
}

impl Cell {
    fn sql(&self) -> Sql {
        match self {
            Self::Null => Sql::Null,
            Self::Integer(value) => Sql::Integer(*value),
            Self::Text(value) => Sql::Text(value.clone()),
        }
    }

    fn number(&self) -> Option<i64> {
        if let Self::Integer(value) = self {
            Some(*value)
        } else {
            None
        }
    }

    fn text(&self) -> Option<&str> {
        if let Self::Text(value) = self {
            Some(value)
        } else {
            None
        }
    }
}

type Record = Vec<Cell>;
type Records = BTreeMap<String, Record>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Snapshot(Vec<Records>);

#[derive(Clone)]
pub(crate) struct Capture {
    pub(crate) image: Snapshot,
    pub(crate) root: PathBuf,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Choice {
    Pc,
    Phone,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Conflict {
    pub(crate) table: String,
    pub(crate) title: String,
    pub(crate) field: String,
    pub(crate) pc: String,
    pub(crate) phone: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct TransferFile {
    pub(crate) key: String,
    pub(crate) size: u64,
}

impl Snapshot {
    pub(crate) fn empty() -> Self {
        Self(vec![BTreeMap::new(); TABLES.len()])
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.0.len() != TABLES.len() {
            return Err(invalid("Несовместимая таблица KHAZ'VER."));
        }
        for (table, records) in TABLES.iter().zip(&self.0) {
            let width = table.columns.split(',').count();
            if records.len() > 300_000 {
                return Err(invalid(
                    "Превышен размер рабочего набора для синхронизации.",
                ));
            }
            for (key, row) in records {
                if row.len() != width || make_key(row, table.keys)? != *key {
                    return Err(invalid("Получена запись с неверным идентификатором."));
                }
            }
        }
        self.files()?;
        Ok(())
    }

    pub(crate) fn files(&self) -> Result<BTreeMap<String, TransferFile>> {
        let index = TABLES
            .iter()
            .position(|table| table.sql == "attachments")
            .unwrap();
        let mut files = BTreeMap::new();
        for row in self.0[index].values() {
            let key = row
                .get(3)
                .and_then(Cell::text)
                .filter(|key| valid_key(key))
                .ok_or_else(|| invalid("Некорректный ключ вложения."))?;
            let size = row
                .get(5)
                .and_then(Cell::number)
                .filter(|size| (0..=256 * 1024 * 1024).contains(size))
                .ok_or_else(|| invalid("Некорректный размер вложения."))?
                as u64;
            if files
                .insert(
                    key.into(),
                    TransferFile {
                        key: key.into(),
                        size,
                    },
                )
                .is_some()
            {
                return Err(invalid("Повторный ключ вложения."));
            }
        }
        Ok(files)
    }
}

fn make_key(row: &[Cell], count: usize) -> Result<String> {
    row[..count]
        .iter()
        .map(|field| {
            field
                .number()
                .filter(|id| (1..(1i64 << 53)).contains(id))
                .map(|id| id.to_string())
                .ok_or_else(|| invalid("Неверный идентификатор записи."))
        })
        .collect::<Result<Vec<_>>>()
        .map(|keys| keys.join(":"))
}

fn read_image(db: &Connection) -> Result<Snapshot> {
    let mut image = Snapshot::empty();
    for (table, records) in TABLES.iter().zip(&mut image.0) {
        let sql = format!("SELECT {} FROM {}", table.columns, table.sql);
        let mut stmt = db.prepare(&sql)?;
        let width = stmt.column_count();
        let mut result = stmt.query([])?;
        while let Some(row) = result.next()? {
            let record = (0..width)
                .map(|col| -> Result<Cell> {
                    match row.get::<_, Sql>(col)? {
                        Sql::Null => Ok(Cell::Null),
                        Sql::Integer(value) => Ok(Cell::Integer(value)),
                        Sql::Text(value) => Ok(Cell::Text(value)),
                        _ => Err(invalid(
                            "В записи базы не поддерживается один из типов полей.",
                        )),
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            records.insert(make_key(&record, table.keys)?, record);
        }
    }
    Ok(image)
}

pub(crate) fn merge(
    base: &Snapshot,
    pc: &Snapshot,
    phone: &Snapshot,
    choice: Option<Choice>,
) -> Result<(Snapshot, Vec<Conflict>)> {
    base.validate()?;
    pc.validate()?;
    phone.validate()?;
    let mut merged = Snapshot::empty();
    let mut conflicts = Vec::new();
    for (index, table) in TABLES.iter().enumerate() {
        let b = &base.0[index];
        let a = &pc.0[index];
        let m = &phone.0[index];
        let keys = b
            .keys()
            .chain(a.keys())
            .chain(m.keys())
            .collect::<BTreeSet<_>>();
        let names = table.columns.split(',').collect::<Vec<_>>();
        for key in keys {
            let before = b.get(key);
            let desktop = a.get(key);
            let mobile = m.get(key);
            let value = if desktop == before || desktop == mobile {
                mobile.cloned()
            } else if mobile == before {
                desktop.cloned()
            } else if let (Some(original), Some(pc_row), Some(phone_row)) =
                (before, desktop, mobile)
            {
                let mut value = original.clone();
                for (column, field) in names.iter().enumerate() {
                    let [old, pc, phone] = [&original[column], &pc_row[column], &phone_row[column]];
                    value[column] = if *field == "revision" {
                        let revision = pc.number().unwrap_or(0).max(phone.number().unwrap_or(0));
                        Cell::Integer(revision.saturating_add(1))
                    } else if pc == old || pc == phone {
                        phone.clone()
                    } else if phone == old {
                        pc.clone()
                    } else if *field == "updated_at" {
                        Cell::Integer(pc.number().unwrap_or(0).max(phone.number().unwrap_or(0)))
                    } else {
                        report(
                            &mut conflicts,
                            table,
                            key,
                            &names,
                            Some(pc_row),
                            Some(phone_row),
                            field,
                            Some(pc),
                            Some(phone),
                        );
                        if matches!(choice, Some(Choice::Phone)) {
                            phone.clone()
                        } else {
                            pc.clone()
                        }
                    };
                }
                Some(value)
            } else {
                report(
                    &mut conflicts,
                    table,
                    key,
                    &names,
                    desktop,
                    mobile,
                    "запись",
                    None,
                    None,
                );
                if matches!(choice, Some(Choice::Phone)) {
                    mobile.cloned()
                } else {
                    desktop.cloned()
                }
            };
            if let Some(row) = value {
                merged.0[index].insert(key.clone(), row);
            }
        }
    }
    Ok((merged, conflicts))
}

#[allow(clippy::too_many_arguments)]
fn report(
    conflicts: &mut Vec<Conflict>,
    table: &Table,
    key: &str,
    names: &[&str],
    pc: Option<&Record>,
    phone: Option<&Record>,
    field: &str,
    pc_value: Option<&Cell>,
    phone_value: Option<&Cell>,
) {
    if conflicts.len() == 100 {
        return;
    }
    let title = names
        .iter()
        .position(|name| matches!(*name, "title" | "name"))
        .and_then(|index| pc.or(phone).and_then(|row| row[index].text()))
        .unwrap_or(key)
        .chars()
        .take(160)
        .collect();
    let label = match field {
        "body" => "текст",
        "title" => "название",
        "state" | "status" | "archived" => "статус",
        "due_at" | "anchor_at" => "срок",
        "category" => "категория",
        "tags" => "теги",
        _ => field,
    };
    let value = |row: Option<&Record>, cell: Option<&Cell>| match cell {
        Some(Cell::Text(value)) => value.chars().take(240).collect(),
        Some(Cell::Integer(value)) => value.to_string(),
        Some(Cell::Null) => "Пусто".into(),
        None if row.is_some() => "Запись существует".into(),
        None => "Запись удалена".into(),
    };
    conflicts.push(Conflict {
        table: table.label.into(),
        title,
        field: label.into(),
        pc: value(pc, pc_value),
        phone: value(phone, phone_value),
    });
}

impl Store {
    pub(crate) fn sync_staging(&self) -> Result<tempfile::TempDir> {
        let base = self.lock()?.boot.base.clone();
        Ok(tempfile::tempdir_in(base)?)
    }

    pub(crate) fn capture_sync(
        &self,
        peer: Option<&str>,
    ) -> Result<(Capture, Snapshot, Option<i64>)> {
        let current = self.lock()?;
        let image = read_image(&current.db)?;
        let history = if let Some(peer) = peer {
            current
                .db
                .query_row(
                    "SELECT snapshot,synchronized_at FROM sync_checkpoint WHERE peer=?1",
                    [peer],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
                )
                .optional()?
        } else {
            None
        };
        let (last, date) = match history {
            None => (Snapshot::empty(), None),
            Some((checkpoint, date)) => (serde_json::from_str(&checkpoint)?, Some(date)),
        };
        Ok((
            Capture {
                image,
                root: current.root.clone(),
            },
            last,
            date,
        ))
    }

    pub(crate) fn sync_date(&self, peer: &str) -> Result<Option<i64>> {
        Ok(self
            .lock()?
            .db
            .query_row(
                "SELECT synchronized_at FROM sync_checkpoint WHERE peer=?1",
                [peer],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub(crate) fn sync_recovery(&self) -> Result<()> {
        let base = self.settings()?.data_dir;
        let dir = base.join("sync-recovery");
        fs::create_dir_all(&dir)?;
        self.backup(&dir.join(format!("{}-{}.zip", crate::BACKUP_NAME, Uuid::new_v4().simple())))
    }

    pub(crate) fn apply_sync(
        &self,
        captured: &Capture,
        image: &Snapshot,
        inbound: &Path,
        peer: Option<&str>,
    ) -> Result<()> {
        image.validate()?;
        let mut current = self.lock()?;
        if current.root != captured.root || read_image(&current.db)? != captured.image {
            return Err(invalid(
                "Рабочие данные изменились во время обмена. Повторите синхронизацию.",
            ));
        }
        let folder = current.root.join(FILES);
        let mut added = Vec::new();
        let result = (|| {
            for file in image.files()?.values() {
                let path = folder.join(&file.key);
                if good_file(&path, file.size) {
                    continue;
                }
                let source = inbound.join(&file.key);
                if !good_file(&source, file.size) {
                    return Err(invalid("Не получено одно из вложений."));
                }
                if path.exists() {
                    return Err(invalid("Локальный файл вложения повреждён."));
                }
                let mut staged = NamedTempFile::new_in(&folder)?;
                copy(&mut File::open(source)?, &mut staged)?;
                staged.as_file().sync_all()?;
                staged
                    .persist_noclobber(&path)
                    .map_err(|error| error.error)?;
                added.push(path);
            }
            let tx = current.db.transaction()?;
            if &captured.image != image {
                tx.pragma_update(None, "defer_foreign_keys", true)?;
                apply_rows(&tx, &captured.image, image)?;
                if read_image(&tx)? != *image || invalid_links(&tx)? {
                    return Err(invalid(
                        "Правки на двух устройствах образовали несовместимые связи. Проверьте проекты и задачи, затем повторите обмен.",
                    ));
                }
            }
            if let Some(peer) = peer {
                tx.execute("INSERT INTO sync_checkpoint VALUES(?1,?2,?3) ON CONFLICT(peer)
                    DO UPDATE SET snapshot=excluded.snapshot,synchronized_at=excluded.synchronized_at",
                    params![peer,serde_json::to_string(image)?,now_ms()])?;
            }
            tx.commit()?;
            Ok(())
        })();
        if result.is_err() {
            for file in added {
                let _ = fs::remove_file(file);
            }
        }
        result
    }
}

pub(crate) fn good_file(path: &Path, size: u64) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == size)
}

pub(crate) fn needed(capture: &Capture, image: &Snapshot) -> Result<Vec<TransferFile>> {
    Ok(image
        .files()?
        .into_values()
        .filter(|file| !good_file(&capture.root.join(FILES).join(&file.key), file.size))
        .collect())
}

pub(crate) fn open_transfer(capture: &Capture, file: &TransferFile) -> Result<File> {
    if capture.image.files()?.get(&file.key) != Some(file) {
        return Err(invalid("Запрошено незарегистрированное вложение."));
    }
    let path = capture.root.join(FILES).join(&file.key);
    if !good_file(&path, file.size) {
        return Err(invalid("Файл вложения изменился. Повторите обмен."));
    }
    Ok(File::open(path)?)
}

fn apply_rows(db: &Connection, before: &Snapshot, after: &Snapshot) -> Result<()> {
    for (idx, table) in TABLES.iter().enumerate().rev() {
        let keys = table
            .columns
            .split(',')
            .take(table.keys)
            .map(|key| format!("{key}=?"))
            .collect::<Vec<_>>()
            .join(" AND ");
        let mut delete = db.prepare(&format!("DELETE FROM {} WHERE {keys}", table.sql))?;
        for (key, row) in &before.0[idx] {
            if !after.0[idx].contains_key(key) {
                delete.execute(params_from_iter(row[..table.keys].iter().map(Cell::sql)))?;
            }
        }
    }
    for (idx, table) in TABLES.iter().enumerate() {
        let columns = table.columns.split(',').collect::<Vec<_>>();
        let bind = vec!["?"; columns.len()].join(",");
        let key = columns[..table.keys].join(",");
        let update = columns[table.keys..]
            .iter()
            .map(|name| format!("{name}=excluded.{name}"))
            .collect::<Vec<_>>()
            .join(",");
        let replace = if update.is_empty() {
            "DO NOTHING".to_string()
        } else {
            format!("DO UPDATE SET {update}")
        };
        let mut save = db.prepare(&format!(
            "INSERT INTO {}({}) VALUES({bind}) ON CONFLICT({key}) {replace}",
            table.sql, table.columns
        ))?;
        for (id, row) in &after.0[idx] {
            let prior = before.0[idx].get(id);
            if prior == Some(row) {
                continue;
            }
            save.execute(params_from_iter(row.iter().map(Cell::sql)))?;
            if table.sql == "reminders" && prior.is_none_or(|old| old[4..7] != row[4..7]) {
                db.execute(
                    "UPDATE reminders SET next_at=anchor_at WHERE id=?1",
                    [row[0].number()],
                )?;
                db.execute(
                    "UPDATE reminder_alerts SET seen=1 WHERE reminder_id=?1",
                    [row[0].number()],
                )?;
            }
        }
    }
    Ok(())
}

fn invalid_links(db: &Connection) -> Result<bool> {
    db.query_row(
        "WITH RECURSIVE
            project_path(source,target) AS (
                SELECT id,parent_id FROM projects WHERE parent_id IS NOT NULL
                UNION SELECT project_path.source,p.parent_id FROM project_path JOIN projects p ON p.id=project_path.target WHERE p.parent_id IS NOT NULL
            ),
            edges(src,dst) AS (SELECT task_id,prerequisite_id FROM task_dependencies UNION SELECT parent_id,id FROM tasks WHERE parent_id IS NOT NULL),
            task_path(source,target) AS (SELECT src,dst FROM edges UNION SELECT task_path.source,edges.dst FROM task_path JOIN edges ON edges.src=task_path.target)
         SELECT EXISTS(SELECT 1 FROM project_path WHERE source=target)
             OR EXISTS(SELECT 1 FROM task_path WHERE source=target)
             OR EXISTS(SELECT 1 FROM edges e JOIN tasks a ON a.id=e.src JOIN tasks b ON b.id=e.dst
                       WHERE a.project_id<>b.project_id OR (a.status='done' AND b.status<>'done'))
             OR EXISTS(SELECT 1 FROM tasks t JOIN stages s ON s.id=t.stage_id WHERE t.project_id<>s.project_id)
             OR EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
        [], |r| r.get(0),
    ).map_err(Into::into)
}

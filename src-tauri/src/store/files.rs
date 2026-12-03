use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{MAIN_DB, OpenFlags, OptionalExtension, backup::NO_PROGRESS};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, copy},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const FILE_LIMIT: u64 = 256 * 1024 * 1024;
const IMAGE_LIMIT: u64 = 12 * 1024 * 1024;
const JSON_LIMIT: u64 = 48 * 1024 * 1024;
const DB_LIMIT: u64 = 4 * 1024 * 1024 * 1024;
const ZIP_LIMIT: u64 = 24 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "camelCase")]
pub enum Owner {
    Document(i64),
    Project(i64),
}

impl Owner {
    fn columns(self) -> (Option<i64>, Option<i64>) {
        match self {
            Self::Document(id) => (Some(id), None),
            Self::Project(id) => (None, Some(id)),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NoteExport {
    format: String,
    version: u32,
    #[serde(flatten)]
    fields: DocumentInput,
    #[serde(default)]
    files: Vec<ExportedAttachment>,
}

#[derive(Serialize, Deserialize)]
struct ExportedAttachment {
    id: i64,
    name: String,
    data: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format: String,
    version: u32,
    schema_version: i64,
    created_at: i64,
}

impl Store {
    pub fn attachments(&self, owner: Owner) -> Result<Vec<Attachment>> {
        owned_files(&self.lock()?.db, owner)
    }

    pub fn add_attachment(&self, owner: Owner, input: &Path) -> Result<Attachment> {
        let mut source = File::open(input)?;
        let name = input
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| invalid("Имя файла не читается."))?;
        let mut current = self.lock()?;
        let folder = current.root.join(FILES);
        let tx = current.db.transaction()?;
        if let Owner::Document(id) = owner {
            if documents::get_document(&tx, id)?.state != "active" {
                return Err(invalid(
                    "Верните документ в рабочий раздел перед добавлением файлов.",
                ));
            }
        } else if let Owner::Project(id) = owner {
            projects::ensure_active_project(&tx, id)?;
        }
        let upload = write_attachment(&folder, name, &mut source)?;
        let result = (|| {
            let id = insert_attachment(&tx, owner, name, &upload)?;
            if let Owner::Project(project) = owner {
                projects::project_log(&tx, project, name, "Добавлен файл")?;
            }
            let result = find_attachment(&tx, id)?;
            tx.commit()?;
            Ok(result)
        })();
        if result.is_err() {
            let _ = fs::remove_file(folder.join(&upload.key));
        }
        result
    }

    pub fn remove_attachment(&self, id: i64) -> Result<()> {
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let item = find_attachment(&tx, id)?;
        let (document, project): (Option<i64>, Option<i64>) = tx.query_row(
            "SELECT document_id,project_id FROM attachments WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if let Some(document) = document {
            let doc = documents::get_document(&tx, document)?;
            if doc.state != "active" {
                return Err(invalid("Восстановите документ перед изменением вложений."));
            }
            let references = format!("attachment:{id}");
            if doc
                .fields
                .body
                .match_indices(&references)
                .any(|(offset, text)| {
                    doc.fields
                        .body
                        .as_bytes()
                        .get(offset + text.len())
                        .is_none_or(|c| !c.is_ascii_digit())
                })
            {
                return Err(invalid(
                    "Сначала удалите ссылку на вложение из текста документа.",
                ));
            }
        }
        if let Some(project) = project {
            projects::ensure_active_project(&tx, project)?;
            projects::project_log(&tx, project, &item.name, "Убрано вложение")?;
        }
        tx.execute("DELETE FROM attachments WHERE id=?1", [id])?;
        tx.commit()?;
        // The DB is authoritative. An interrupted cleanup can leave an
        // unreferenced file, which is never included in backup or export.
        let _ = fs::remove_file(file_path(&current.root, &item.file_key)?);
        Ok(())
    }

    pub fn save_attachment_as(&self, id: i64, target: &Path) -> Result<()> {
        let current = self.lock()?;
        self.guard_target(&current, target)?;
        let item = find_attachment(&current.db, id)?;
        let mut source = File::open(file_path(&current.root, &item.file_key)?)?;
        write_file(target, |file| {
            copy(&mut source, file)?;
            Ok(())
        })
    }

    pub fn attachment(&self, id: i64) -> Result<Attachment> {
        find_attachment(&self.lock()?.db, id)
    }

    pub fn image_data(&self, document: i64, id: i64) -> Result<Option<String>> {
        let current = self.lock()?;
        let item = current
            .db
            .query_row(
                "SELECT * FROM attachments WHERE id=?1 AND document_id=?2",
                params![id, document],
                attachment,
            )
            .optional()?;
        let Some(item) = item.filter(|file| file.size <= IMAGE_LIMIT as i64) else {
            return Ok(None);
        };
        let data = read_bounded(&file_path(&current.root, &item.file_key)?, IMAGE_LIMIT)?;
        let mime = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if data.starts_with(b"\xff\xd8\xff") {
            "image/jpeg"
        } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
            "image/gif"
        } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
            "image/webp"
        } else {
            return Ok(None);
        };
        Ok(Some(format!(
            "data:{mime};base64,{}",
            STANDARD.encode(data)
        )))
    }

    pub fn export_document(&self, id: i64, json: bool, target: &Path) -> Result<()> {
        let current = self.lock()?;
        self.guard_target(&current, target)?;
        let doc = documents::get_document(&current.db, id)?;
        if !json {
            return write_file(target, |file| {
                file.write_all(doc.fields.body.as_bytes())?;
                Ok(())
            });
        }
        let attachments = owned_files(&current.db, Owner::Document(id))?;
        if attachments.iter().map(|file| file.size as u64).sum::<u64>() > JSON_LIMIT {
            return Err(invalid(
                "Вложения документа превышают 48 МБ. Сохраните полную копию ZIP.",
            ));
        }
        let files = attachments
            .into_iter()
            .map(|item| {
                let raw = read_bounded(&file_path(&current.root, &item.file_key)?, JSON_LIMIT)?;
                Ok(ExportedAttachment {
                    id: item.id,
                    name: item.name,
                    data: STANDARD.encode(raw),
                })
            })
            .collect::<Result<_>>()?;
        write_json(
            target,
            &NoteExport {
                format: "nexus-document".into(),
                version: 1,
                fields: doc.fields,
                files,
            },
        )
    }

    pub fn import_document(&self, kind: &str, source: &Path) -> Result<Document> {
        let extension = source
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let export = if extension == "json" {
            let raw = read_bounded(source, JSON_LIMIT * 2)?;
            let item: NoteExport =
                serde_json::from_slice(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw))?;
            if item.format != "nexus-document" || item.version != 1 {
                return Err(invalid("Выберите документ в формате KHAZ'VER JSON."));
            }
            item
        } else if extension == "md" || extension == "markdown" {
            let raw = read_bounded(source, 2 * 1024 * 1024)?;
            let body = String::from_utf8(raw)
                .map_err(|_| invalid("Текст Markdown должен быть в UTF-8."))?;
            let body = body.trim_start_matches('\u{feff}').to_owned();
            let title = source
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Импортированный документ");
            return self.create_document(
                kind,
                DocumentInput {
                    title: title.to_owned(),
                    body,
                    category: String::new(),
                    tags: String::new(),
                    favorite: false,
                    pinned: false,
                    color: "none".into(),
                },
            );
        } else {
            return Err(invalid("Выберите файл Markdown или KHAZ'VER JSON."));
        };
        let mut current = self.lock()?;
        let folder = current.root.join(FILES);
        let tx = current.db.transaction()?;
        let mut writes = Vec::new();
        let result = (|| {
            let id = documents::insert_document(&tx, kind, &export.fields)?;
            let mut replacements = HashMap::new();
            let mut total = 0;
            for file in export.files {
                if replacements.contains_key(&file.id) {
                    return Err(invalid("В файле повторяются вложения."));
                }
                let data = STANDARD
                    .decode(file.data)
                    .map_err(|_| invalid("Некорректное вложение в JSON."))?;
                total += data.len() as u64;
                if total > JSON_LIMIT {
                    return Err(invalid("Импорт превышает 48 МБ вложений."));
                }
                let upload = write_attachment(&folder, &file.name, &mut data.as_slice())?;
                writes.push(folder.join(&upload.key));
                let new_id = insert_attachment(&tx, Owner::Document(id), &file.name, &upload)?;
                replacements.insert(file.id, new_id);
            }
            let body = replace_attachment_ids(&export.fields.body, &replacements);
            tx.execute(
                "UPDATE documents SET body=?1 WHERE id=?2",
                params![body, id],
            )?;
            let doc = documents::get_document(&tx, id)?;
            tx.commit()?;
            Ok(doc)
        })();
        if result.is_err() {
            for path in writes {
                let _ = fs::remove_file(path);
            }
        }
        result
    }

    pub fn backup(&self, target: &Path) -> Result<()> {
        let current = self.lock()?;
        self.guard_target(&current, target)?;
        let work = tempfile::tempdir_in(&current.boot.base)?;
        let snapshot = work.path().join(DB_NAME);
        current.db.backup(MAIN_DB, &snapshot, NO_PROGRESS)?;
        let files = rows(
            &current.db,
            "SELECT * FROM attachments ORDER BY id",
            [],
            attachment,
        )?;
        write_file(target, |file| {
            let mut archive = ZipWriter::new(file);
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .large_file(true);
            archive.start_file("manifest.json", options)?;
            serde_json::to_writer(
                &mut archive,
                &Manifest {
                    format: "nexus-workspace".into(),
                    version: 1,
                    schema_version: SCHEMA_VERSION,
                    created_at: now_ms(),
                },
            )?;
            archive.start_file(DB_NAME, options)?;
            copy(&mut File::open(snapshot)?, &mut archive)?;
            for item in files {
                let mut source = File::open(file_path(&current.root, &item.file_key)?)?;
                if source.metadata()?.len() != item.size as u64 {
                    return Err(invalid(format!(
                        "Размер вложения «{}» отличается от записи в базе.",
                        item.name
                    )));
                }
                archive.start_file(format!("{FILES}/{}", item.file_key), options)?;
                copy(&mut source, &mut archive)?;
            }
            archive.finish()?;
            Ok(())
        })
    }

    pub fn restore(&self, source: &Path) -> Result<()> {
        let mut current = self.lock()?;
        let mut archive = ZipArchive::new(File::open(source)?)?;
        if archive.len() > 20_002 {
            return Err(invalid("Слишком много файлов в резервной копии."));
        }
        let manifest: Manifest = {
            let entry = archive.by_name("manifest.json")?;
            serde_json::from_reader(entry.take(16_384))?
        };
        if manifest.format != "nexus-workspace"
            || manifest.version != 1
            || !(1..=SCHEMA_VERSION).contains(&manifest.schema_version)
        {
            return Err(invalid(
                "Формат или версия резервной копии не поддерживаются.",
            ));
        }
        let base = current.boot.base.canonicalize()?;
        let staging = tempfile::tempdir_in(&base)?;
        fs::create_dir(staging.path().join(FILES))?;
        let mut extracted = HashSet::new();
        let mut total_bytes = 0;
        for index in 0..archive.len() {
            let mut item = archive.by_index(index)?;
            let name = item.name().to_string();
            if !extracted.insert(name.clone()) {
                return Err(invalid("В архиве повторяются пути."));
            }
            if name == "manifest.json" {
                continue;
            }
            let (target, ceiling) = if name == DB_NAME {
                (staging.path().join(DB_NAME), DB_LIMIT)
            } else if let Some(key) = name
                .strip_prefix(&format!("{FILES}/"))
                .filter(|key| valid_key(key))
            {
                (staging.path().join(FILES).join(key), FILE_LIMIT)
            } else {
                return Err(invalid("В резервной копии обнаружен неизвестный путь."));
            };
            let size = item.size();
            total_bytes += size.min(ZIP_LIMIT + 1);
            if !item.is_file() || size > ceiling || total_bytes > ZIP_LIMIT {
                return Err(invalid(
                    "Файл резервной копии повреждён или превышает допустимый размер.",
                ));
            }
            let mut file = File::create(target)?;
            if copy(&mut (&mut item).take(size + 1), &mut file)? != size {
                return Err(invalid(
                    "Размер файла в архиве не совпадает с его содержимым.",
                ));
            }
            file.sync_all()?;
        }
        if !extracted.contains(DB_NAME) {
            return Err(invalid("В резервной копии отсутствует база данных."));
        }
        validate_workspace(staging.path(), manifest.schema_version)?;
        self.activate(&mut current, base, staging)
    }

    pub fn move_data(&self, parent: &Path) -> Result<()> {
        let mut current = self.lock()?;
        let base = parent.canonicalize()?;
        #[cfg(windows)]
        if !matches!(base.components().next(),
            Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
        {
            return Err(invalid("Выберите папку на локальном диске."));
        }
        if base == current.boot.base.canonicalize()? {
            return Ok(());
        }
        if base.starts_with(current.root.canonicalize()?) {
            return Err(invalid(
                "Выберите папку за пределами текущего каталога рабочей базы.",
            ));
        }
        let staging = tempfile::tempdir_in(&base)?;
        fs::create_dir(staging.path().join(FILES))?;
        current
            .db
            .backup(MAIN_DB, staging.path().join(DB_NAME), NO_PROGRESS)?;
        for item in rows(&current.db, "SELECT * FROM attachments", [], attachment)? {
            let source = file_path(&current.root, &item.file_key)?;
            let target = file_path(staging.path(), &item.file_key)?;
            fs::copy(source, &target)?;
            fs::OpenOptions::new()
                .write(true)
                .open(target)?
                .sync_all()?;
        }
        validate_workspace(staging.path(), SCHEMA_VERSION)?;
        self.activate(&mut current, base, staging)
    }

    fn activate(
        &self,
        current: &mut Workspace,
        base: PathBuf,
        staging: tempfile::TempDir,
    ) -> Result<()> {
        let generation = new_generation();
        let root = base.join(&generation);
        fs::rename(staging.path(), &root)?;
        let db = open_db(&root.join(DB_NAME))?;
        let boot = Boot {
            base,
            generation,
            close_to_tray: current.boot.close_to_tray,
        };
        write_json(&self.config, &boot)?;
        *current = Workspace { boot, root, db };
        Ok(())
    }

    fn guard_target(&self, current: &Workspace, target: &Path) -> Result<()> {
        let parent = target
            .parent()
            .ok_or_else(|| invalid("Укажите путь для сохранения."))?
            .canonicalize()?;
        let name = target
            .file_name()
            .ok_or_else(|| invalid("Укажите имя файла."))?;
        if parent.starts_with(current.root.canonicalize()?)
            || (parent == self.config.parent().unwrap().canonicalize()?
                && name
                    .to_string_lossy()
                    .eq_ignore_ascii_case("workspace.json"))
        {
            return Err(invalid(
                "Для экспорта выберите папку за пределами рабочего хранилища KHAZ'VER.",
            ));
        }
        Ok(())
    }
}

fn owned_files(db: &Connection, owner: Owner) -> Result<Vec<Attachment>> {
    let (document, project) = owner.columns();
    rows(
        db,
        "SELECT * FROM attachments WHERE document_id=?1 OR project_id=?2 ORDER BY created_at DESC,id DESC",
        params![document, project],
        attachment,
    )
}

fn find_attachment(db: &Connection, id: i64) -> Result<Attachment> {
    db.query_row("SELECT * FROM attachments WHERE id=?1", [id], attachment)
        .optional()?
        .ok_or_else(|| invalid("Вложение не найдено."))
}

fn file_path(root: &Path, key: &str) -> Result<PathBuf> {
    if !valid_key(key) {
        return Err(invalid("Некорректный идентификатор вложения."));
    }
    Ok(root.join(FILES).join(key))
}

struct Uploaded {
    key: String,
    length: u64,
}

fn write_attachment(folder: &Path, name: &str, source: &mut impl Read) -> Result<Uploaded> {
    if name.is_empty()
        || name.len() > 1024
        || name.contains(['/', '\\', '\0'])
        || name == "."
        || name == ".."
    {
        return Err(invalid("Некорректное имя вложения."));
    }
    let key = Uuid::new_v4().simple().to_string();
    let mut staging = NamedTempFile::new_in(folder)?;
    let length = copy(&mut source.take(FILE_LIMIT + 1), &mut staging)?;
    if length > FILE_LIMIT {
        return Err(invalid("Размер одного вложения ограничен 256 МБ."));
    }
    staging.as_file().sync_all()?;
    staging
        .persist_noclobber(folder.join(&key))
        .map_err(|error| error.error)?;
    Ok(Uploaded { key, length })
}

fn insert_attachment(db: &Connection, owner: Owner, name: &str, upload: &Uploaded) -> Result<i64> {
    let (document, project) = owner.columns();
    let id = new_id(db, "attachments")?;
    db.execute(
        "INSERT INTO attachments(id,document_id,project_id,file_key,name,size,created_at)
                VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![
            id,
            document,
            project,
            upload.key,
            name,
            upload.length as i64,
            now_ms()
        ],
    )?;
    Ok(id)
}

fn write_file(path: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    let mut file = NamedTempFile::new_in(
        path.parent()
            .ok_or_else(|| invalid("Укажите каталог файла."))?,
    )?;
    write(file.as_file_mut())?;
    commit_file(file, path)
}

fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(invalid("Файл превышает допустимый размер."));
    }
    Ok(data)
}

fn validate_workspace(root: &Path, expected_version: i64) -> Result<()> {
    let db = Connection::open_with_flags(root.join(DB_NAME), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let integrity: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    let foreign_keys: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
        [],
        |r| r.get(0),
    )?;
    if version != expected_version || integrity != "ok" || foreign_keys {
        return Err(invalid(
            "База из резервной копии не прошла проверку целостности.",
        ));
    }
    for item in rows(&db, "SELECT * FROM attachments", [], attachment)? {
        let path = file_path(root, &item.file_key)?;
        if fs::metadata(path)?.len() != item.size as u64 {
            return Err(invalid(format!("Повреждено вложение «{}».", item.name)));
        }
    }
    Ok(())
}

fn replace_attachment_ids(body: &str, replacements: &HashMap<i64, i64>) -> String {
    let prefix = "attachment:";
    let mut chunks = body.split(prefix);
    let mut new_body = chunks.next().unwrap_or_default().to_owned();
    for chunk in chunks {
        let digits = chunk.bytes().take_while(|c| c.is_ascii_digit()).count();
        new_body.push_str(prefix);
        match chunk[..digits]
            .parse()
            .ok()
            .and_then(|key| replacements.get(&key))
        {
            Some(id) => new_body.push_str(&id.to_string()),
            None => new_body.push_str(&chunk[..digits]),
        }
        new_body.push_str(&chunk[digits..]);
    }
    new_body
}

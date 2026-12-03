use super::*;
use rusqlite::OptionalExtension;

const KINDS: &[&str] = &["note", "knowledge"];
const COLORS: &[&str] = &["none", "red", "amber", "green", "blue", "violet"];

impl Store {
    pub fn documents(&self, kind: &str, state: &str, query: &str) -> Result<Vec<Document>> {
        choice(kind, KINDS)?;
        choice(state, &["active", "archived", "deleted"])?;
        let current = self.lock()?;
        let projection = "SELECT d.id,d.kind,d.title,substr(d.body,1,220) body,d.category,d.tags,
             d.favorite,d.pinned,d.color,d.state,d.revision,d.created_at,d.updated_at";
        if query.trim().is_empty() {
            return rows(
                &current.db,
                &format!(
                    "{projection} FROM documents d
                WHERE d.kind=?1 AND d.state=?2 ORDER BY d.pinned DESC,d.updated_at DESC,d.id DESC"
                ),
                params![kind, state],
                document,
            );
        }
        let search = fts_query(query)?;
        if search.is_empty() {
            return Ok(Vec::new());
        }
        rows(
            &current.db,
            &format!(
                "{projection} FROM documents_fts
            JOIN documents d ON d.id=documents_fts.rowid
            WHERE documents_fts MATCH ?1 AND d.kind=?2 AND d.state=?3
            ORDER BY bm25(documents_fts, 8.0, 1.0, 2.0, 2.0),d.updated_at DESC"
            ),
            params![search, kind, state],
            document,
        )
    }

    pub fn document(&self, id: i64) -> Result<Document> {
        get_document(&self.lock()?.db, id)
    }

    pub fn create_document(&self, kind: &str, fields: DocumentInput) -> Result<Document> {
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let id = insert_document(&tx, kind, &fields)?;
        let result = get_document(&tx, id)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn save_document(&self, id: i64, revision: i64, fields: DocumentInput) -> Result<Document> {
        validate_document(&fields)?;
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let prev = get_document(&tx, id)?;
        if prev.state != "active" {
            return Err(invalid(
                "Верните документ из архива или корзины перед редактированием.",
            ));
        }
        if prev.revision != revision {
            return Err(invalid(
                "Документ уже изменён. Откройте его заново перед сохранением.",
            ));
        }
        if prev.fields != fields {
            update_document(&tx, &prev, &fields, "Изменён")?;
        }
        let result = get_document(&tx, id)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn document_state(&self, id: i64, state: &str) -> Result<()> {
        choice(state, &["active", "archived", "deleted"])?;
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let prev = get_document(&tx, id)?;
        if prev.state != state {
            let now = now_ms();
            tx.execute(
                "UPDATE documents SET state=?1,revision=revision+1,updated_at=?2 WHERE id=?3",
                params![state, now, id],
            )?;
            let action = match state {
                "active" => "Восстановлен",
                "archived" => "Архивирован",
                _ => "Перемещён в корзину",
            };
            record(&tx, &prev.kind, id, &prev.fields.title, action, now)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn document_history(&self, id: i64) -> Result<Vec<History>> {
        let current = self.lock()?;
        let snapshots = rows(
            &current.db,
            "SELECT id,snapshot,changed_at FROM document_history WHERE document_id=?1 ORDER BY changed_at DESC,id DESC",
            [id],
            |row| Ok((row.get(0)?, row.get::<_, String>(1)?, row.get(2)?)),
        )?;
        snapshots
            .into_iter()
            .map(|(id, raw, changed_at)| {
                Ok(History {
                    id,
                    changed_at,
                    snapshot: serde_json::from_str(&raw)?,
                })
            })
            .collect()
    }

    pub fn restore_document_version(&self, id: i64, version: i64) -> Result<Document> {
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let prev = get_document(&tx, id)?;
        if prev.state != "active" {
            return Err(invalid(
                "Верните документ в рабочий раздел перед восстановлением версии.",
            ));
        }
        let raw: String = tx
            .query_row(
                "SELECT snapshot FROM document_history WHERE document_id=?1 AND id=?2",
                params![id, version],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| invalid("Версия документа не найдена."))?;
        let archived: Document = serde_json::from_str(&raw)?;
        update_document(&tx, &prev, &archived.fields, "Восстановлена версия")?;
        let result = get_document(&tx, id)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn search_knowledge(&self, query: &str) -> Result<Vec<Document>> {
        self.documents("knowledge", "active", query)
    }
}

pub(super) fn get_document(db: &Connection, id: i64) -> Result<Document> {
    db.query_row("SELECT * FROM documents WHERE id=?1", [id], document)
        .optional()?
        .ok_or_else(|| invalid("Документ не найден."))
}

pub(super) fn insert_document(db: &Connection, kind: &str, fields: &DocumentInput) -> Result<i64> {
    choice(kind, KINDS)?;
    validate_document(fields)?;
    let now = now_ms();
    let id = new_id(db, "documents")?;
    db.execute(
        "INSERT INTO documents(id,kind,title,body,category,tags,favorite,pinned,color,created_at,updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10)",
        params![id,kind,fields.title.trim(),fields.body,fields.category.trim(),fields.tags,
            fields.favorite,fields.pinned,fields.color,now],
    )?;
    record(db, kind, id, fields.title.trim(), "Создан", now)?;
    Ok(id)
}

fn validate_document(fields: &DocumentInput) -> Result<()> {
    title(&fields.title)?;
    checked_text(&fields.body, 2 * 1024 * 1024, "Текст")?;
    checked_text(&fields.category, 160, "Категория")?;
    checked_text(&fields.tags, 1200, "Теги")?;
    choice(&fields.color, COLORS)
}

fn update_document(
    db: &Connection,
    prev: &Document,
    fields: &DocumentInput,
    action: &str,
) -> Result<()> {
    let now = now_ms();
    db.execute(
        "INSERT INTO document_history(id,document_id,snapshot,changed_at) VALUES (?1,?2,?3,?4)",
        params![
            new_id(db, "document_history")?,
            prev.id,
            serde_json::to_string(prev)?,
            now
        ],
    )?;
    db.execute(
        "UPDATE documents SET title=?1,body=?2,category=?3,tags=?4,favorite=?5,pinned=?6,color=?7,
          revision=revision+1,updated_at=?8 WHERE id=?9",
        params![
            fields.title.trim(),
            fields.body,
            fields.category.trim(),
            fields.tags,
            fields.favorite,
            fields.pinned,
            fields.color,
            now,
            prev.id
        ],
    )?;
    record(db, &prev.kind, prev.id, fields.title.trim(), action, now)
}

fn fts_query(raw: &str) -> Result<String> {
    checked_text(raw, 512, "Поиск")?;
    Ok(raw
        .split(|c: char| !c.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .take(20)
        .map(|term| format!("\"{term}\"*"))
        .collect::<Vec<_>>()
        .join(" AND "))
}

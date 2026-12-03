use super::*;
use rusqlite::OptionalExtension;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDetail {
    pub project: Project,
    pub stages: Vec<Stage>,
    pub tasks: Vec<Task>,
    pub notes: Vec<Document>,
    pub journal: Vec<Activity>,
}

impl Store {
    pub fn projects(&self, archived: bool) -> Result<Vec<Project>> {
        rows(
            &self.lock()?.db,
            &format!("{PROJECT_ROWS} WHERE p.archived=?1 ORDER BY p.updated_at DESC,p.id DESC"),
            [archived],
            project,
        )
    }

    pub fn project_detail(&self, id: i64) -> Result<ProjectDetail> {
        let current = self.lock()?;
        let db = &current.db;
        Ok(ProjectDetail {
            project: get_project(db, id)?,
            stages: rows(
                db,
                "SELECT id,title FROM stages WHERE project_id=?1 ORDER BY created_at,id",
                [id],
                |r| {
                    Ok(Stage {
                        id: r.get(0)?,
                        title: r.get(1)?,
                    })
                },
            )?,
            tasks: rows(
                db,
                "SELECT t.*,(SELECT group_concat(prerequisite_id) FROM task_dependencies
                 WHERE task_id=t.id) requirements FROM tasks t WHERE t.project_id=?1 ORDER BY t.created_at,t.id",
                [id],
                task,
            )?,
            notes: rows(
                db,
                "SELECT d.id,d.title,substr(d.body,1,220) body,d.kind,d.category,d.tags,d.favorite,
                 d.pinned,d.color,d.state,d.revision,d.created_at,d.updated_at
                 FROM documents d JOIN project_notes pn ON pn.document_id=d.id
                 WHERE pn.project_id=?1 AND d.state<>'deleted' ORDER BY d.title",
                [id],
                document,
            )?,
            journal: rows(
                db,
                "SELECT * FROM journal WHERE entity='project' AND entity_id=?1
                 ORDER BY at DESC,id DESC LIMIT 200",
                [id],
                activity,
            )?,
        })
    }

    pub fn save_project(&self, id: Option<i64>, fields: ProjectInput) -> Result<Project> {
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let id = save_project_row(&tx, id, &fields)?;
        let result = get_project(&tx, id)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn archive_project(&self, id: i64, archived: bool) -> Result<()> {
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let project = get_project(&tx, id)?;
        tx.execute(
            "UPDATE projects SET archived=?1,updated_at=?2 WHERE id=?3",
            params![archived, now_ms(), id],
        )?;
        record(
            &tx,
            "project",
            id,
            &project.fields.title,
            if archived {
                "Архивирован"
            } else {
                "Восстановлен"
            },
            now_ms(),
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn save_stage(&self, project: i64, stage: Option<i64>, name: &str) -> Result<()> {
        let name = title(name)?;
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        ensure_active_project(&tx, project)?;
        if let Some(id) = stage {
            if tx.execute(
                "UPDATE stages SET title=?1 WHERE id=?2 AND project_id=?3",
                params![name, id, project],
            )? != 1
            {
                return Err(invalid("Этап не найден."));
            }
        } else {
            tx.execute(
                "INSERT INTO stages(id,project_id,title,created_at) VALUES (?1,?2,?3,?4)",
                params![new_id(&tx, "stages")?, project, name, now_ms()],
            )?;
        }
        project_log(&tx, project, &format!("Этап: {name}"), "Сохранён")?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_stage(&self, project: i64, stage: i64) -> Result<()> {
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        ensure_active_project(&tx, project)?;
        let name: String = tx
            .query_row(
                "SELECT title FROM stages WHERE id=?1 AND project_id=?2",
                params![stage, project],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| invalid("Этап не найден."))?;
        tx.execute("DELETE FROM stages WHERE id=?1", [stage])?;
        project_log(&tx, project, &format!("Этап: {name}"), "Удалён")?;
        tx.commit()?;
        Ok(())
    }

    pub fn save_task(&self, id: Option<i64>, fields: TaskInput) -> Result<i64> {
        let name = title(&fields.title)?;
        checked_text(&fields.body, 256 * 1024, "Описание")?;
        choice(&fields.status, &["todo", "doing", "done"])?;
        choice(&fields.priority, PRIORITIES)?;
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        ensure_active_project(&tx, fields.project_id)?;
        if let Some(parent) = fields.parent_id {
            ensure_task_in_project(&tx, parent, fields.project_id)?;
        }
        if let Some(stage) = fields.stage_id {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM stages WHERE id=?1 AND project_id=?2)",
                params![stage, fields.project_id],
                |r| r.get(0),
            )?;
            if !exists {
                return Err(invalid("Этап выбран из другого проекта."));
            }
        }
        let now = now_ms();
        let task_id = if let Some(id) = id {
            ensure_task_in_project(&tx, id, fields.project_id)?;
            tx.execute(
                "UPDATE tasks SET parent_id=?1,stage_id=?2,title=?3,body=?4,status=?5,
                priority=?6,due_at=?7,updated_at=?8 WHERE id=?9",
                params![
                    fields.parent_id,
                    fields.stage_id,
                    name,
                    fields.body,
                    fields.status,
                    fields.priority,
                    fields.due_at,
                    now,
                    id
                ],
            )?;
            id
        } else {
            let id = new_id(&tx, "tasks")?;
            tx.execute("INSERT INTO tasks(id,project_id,parent_id,stage_id,title,body,status,priority,due_at,created_at,updated_at)
                VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10)",
                params![id,fields.project_id,fields.parent_id,fields.stage_id,name,fields.body,fields.status,
                    fields.priority,fields.due_at,now])?;
            id
        };
        tx.execute("DELETE FROM task_dependencies WHERE task_id=?1", [task_id])?;
        for requirement in fields.dependencies {
            if requirement == task_id {
                return Err(invalid("Задача не может зависеть от самой себя."));
            }
            ensure_task_in_project(&tx, requirement, fields.project_id)?;
            tx.execute(
                "INSERT OR IGNORE INTO task_dependencies VALUES (?1,?2)",
                params![task_id, requirement],
            )?;
        }
        let cycle: bool = tx.query_row(
            "WITH RECURSIVE edges(src,dst) AS (
                SELECT task_id,prerequisite_id FROM task_dependencies
                UNION ALL SELECT parent_id,id FROM tasks WHERE project_id=?1 AND parent_id IS NOT NULL
             ), walk(id) AS (
                SELECT dst FROM edges WHERE src=?2
                UNION SELECT edges.dst FROM edges JOIN walk ON edges.src=walk.id
             ) SELECT EXISTS(SELECT 1 FROM walk WHERE id=?2)",
            params![fields.project_id,task_id], |r| r.get(0),
        )?;
        if cycle {
            return Err(invalid(
                "Изменение создаёт цикл в дереве задач или зависимостях.",
            ));
        }
        let blocked: Option<String> = tx
            .query_row(
                "SELECT t.title FROM tasks t WHERE t.project_id=?1 AND t.status='done' AND (
                EXISTS (SELECT 1 FROM tasks c WHERE c.parent_id=t.id AND c.status<>'done')
                OR EXISTS (SELECT 1 FROM task_dependencies d JOIN tasks r ON r.id=d.prerequisite_id
                    WHERE d.task_id=t.id AND r.status<>'done')
             ) LIMIT 1",
                [fields.project_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(title) = blocked {
            return Err(invalid(format!(
                "Сначала согласуйте статусы задачи «{title}», её подзадач и зависимостей."
            )));
        }
        project_log(
            &tx,
            fields.project_id,
            &format!("Задача: {name}"),
            if id.is_some() {
                "Изменена"
            } else {
                "Создана"
            },
        )?;
        tx.commit()?;
        Ok(task_id)
    }

    pub fn delete_task(&self, project: i64, id: i64) -> Result<()> {
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        ensure_active_project(&tx, project)?;
        ensure_task_in_project(&tx, id, project)?;
        let linked: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM tasks WHERE parent_id=?1 UNION ALL
                SELECT 1 FROM task_dependencies WHERE prerequisite_id=?1)",
            [id],
            |r| r.get(0),
        )?;
        if linked {
            return Err(invalid(
                "Сначала перенесите подзадачи и снимите входящие зависимости.",
            ));
        }
        let name: String =
            tx.query_row("SELECT title FROM tasks WHERE id=?1", [id], |r| r.get(0))?;
        tx.execute("DELETE FROM tasks WHERE id=?1", [id])?;
        project_log(&tx, project, &format!("Задача: {name}"), "Удалена")?;
        tx.commit()?;
        Ok(())
    }

    pub fn link_project_note(&self, project: i64, document: i64, linked: bool) -> Result<()> {
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        ensure_active_project(&tx, project)?;
        let doc = documents::get_document(&tx, document)?;
        let changed = if linked {
            if doc.state != "active" {
                return Err(invalid("Выберите документ из рабочего раздела."));
            }
            tx.execute(
                "INSERT OR IGNORE INTO project_notes VALUES (?1,?2)",
                params![project, document],
            )?
        } else {
            tx.execute(
                "DELETE FROM project_notes WHERE project_id=?1 AND document_id=?2",
                params![project, document],
            )?
        };
        if changed != 0 {
            project_log(
                &tx,
                project,
                &doc.fields.title,
                if linked {
                    "Документ прикреплён"
                } else {
                    "Связь с документом снята"
                },
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn ideas(&self, archived: bool) -> Result<Vec<Idea>> {
        rows(
            &self.lock()?.db,
            "SELECT * FROM ideas WHERE archived=?1 ORDER BY updated_at DESC,id DESC",
            [archived],
            idea,
        )
    }

    pub fn save_idea(&self, id: Option<i64>, fields: IdeaInput) -> Result<i64> {
        let name = title(&fields.title)?;
        checked_text(&fields.body, 256 * 1024, "Описание")?;
        checked_text(&fields.category, 160, "Категория")?;
        choice(&fields.priority, PRIORITIES)?;
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let now = now_ms();
        let key = if let Some(id) = id {
            if tx.execute("UPDATE ideas SET title=?1,body=?2,category=?3,priority=?4,project_id=?5,updated_at=?6
                WHERE id=?7 AND archived=0", params![name,fields.body,fields.category.trim(),fields.priority,
                    fields.project_id,now,id])? != 1 {
                return Err(invalid("Активная идея не найдена."));
            }
            id
        } else {
            let id = new_id(&tx, "ideas")?;
            tx.execute(
                "INSERT INTO ideas(id,title,body,category,priority,project_id,created_at,updated_at)
                VALUES (?1,?2,?3,?4,?5,?6,?7,?7)",
                params![
                    id,
                    name,
                    fields.body,
                    fields.category.trim(),
                    fields.priority,
                    fields.project_id,
                    now
                ],
            )?;
            id
        };
        record(
            &tx,
            "idea",
            key,
            name,
            if id.is_some() {
                "Изменена"
            } else {
                "Добавлена"
            },
            now,
        )?;
        tx.commit()?;
        Ok(key)
    }

    pub fn archive_idea(&self, id: i64, archived: bool) -> Result<()> {
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let entry = get_idea(&tx, id)?;
        tx.execute(
            "UPDATE ideas SET archived=?1,updated_at=?2 WHERE id=?3",
            params![archived, now_ms(), id],
        )?;
        record(
            &tx,
            "idea",
            id,
            &entry.fields.title,
            if archived {
                "Архивирована"
            } else {
                "Восстановлена"
            },
            now_ms(),
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn convert_idea(&self, id: i64) -> Result<i64> {
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let entry = get_idea(&tx, id)?;
        if let Some(existing) = entry.converted_project_id {
            return Ok(existing);
        }
        if entry.archived {
            return Err(invalid("Верните идею из архива перед преобразованием."));
        }
        let fields = ProjectInput {
            title: entry.fields.title.clone(),
            body: entry.fields.body,
            number: String::new(),
            parent_id: None,
            status: "planned".into(),
            priority: entry.fields.priority,
            due_at: None,
        };
        let project = save_project_row(&tx, None, &fields)?;
        tx.execute(
            "UPDATE ideas SET converted_project_id=?1,updated_at=?2 WHERE id=?3",
            params![project, now_ms(), id],
        )?;
        record(&tx, "idea", id, &fields.title, "Создан проект", now_ms())?;
        tx.commit()?;
        Ok(project)
    }
}

fn get_project(db: &Connection, id: i64) -> Result<Project> {
    db.query_row(&format!("{PROJECT_ROWS} WHERE p.id=?1"), [id], project)
        .optional()?
        .ok_or_else(|| invalid("Проект не найден."))
}

fn get_idea(db: &Connection, id: i64) -> Result<Idea> {
    db.query_row("SELECT * FROM ideas WHERE id=?1", [id], idea)
        .optional()?
        .ok_or_else(|| invalid("Идея не найдена."))
}

pub(super) fn ensure_active_project(db: &Connection, id: i64) -> Result<()> {
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1 AND archived=0)",
        [id],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(invalid("Активный проект не найден."));
    }
    Ok(())
}

pub(super) fn project_log(db: &Connection, id: i64, name: &str, action: &str) -> Result<()> {
    let now = now_ms();
    db.execute(
        "UPDATE projects SET updated_at=?1 WHERE id=?2",
        params![now, id],
    )?;
    record(db, "project", id, name, action, now)
}

fn ensure_task_in_project(db: &Connection, task: i64, project: i64) -> Result<()> {
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM tasks WHERE id=?1 AND project_id=?2)",
        params![task, project],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(invalid("Задача не найдена в этом проекте."));
    }
    Ok(())
}

fn save_project_row(db: &Connection, id: Option<i64>, fields: &ProjectInput) -> Result<i64> {
    let name = title(&fields.title)?;
    let number = checked_text(fields.number.trim(), 64, "Номер")?;
    checked_text(&fields.body, 256 * 1024, "Описание")?;
    choice(&fields.status, &["planned", "active", "paused", "done"])?;
    choice(&fields.priority, PRIORITIES)?;
    if let Some(key) = id {
        ensure_active_project(db, key)?;
    }
    if let Some(parent) = fields.parent_id {
        // A project whose parent has been archived can still be edited.
        let parent_exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
            [parent],
            |r| r.get(0),
        )?;
        if !parent_exists {
            return Err(invalid("Родительский проект не найден."));
        }
        if let Some(key) = id {
            let cycle: bool = db.query_row(
                "WITH RECURSIVE ancestors(id) AS (
                     SELECT ?1 UNION SELECT p.parent_id FROM projects p JOIN ancestors a ON p.id=a.id
                     WHERE p.parent_id IS NOT NULL
                 ) SELECT EXISTS(SELECT 1 FROM ancestors WHERE id=?2)", params![parent,key], |r| r.get(0),
            )?;
            if cycle {
                return Err(invalid("Выберите родителя вне ветви этого проекта."));
            }
        }
    }
    let now = now_ms();
    let key = if let Some(key) = id {
        db.execute("UPDATE projects SET parent_id=?1,title=?2,body=?3,status=?4,priority=?5,due_at=?6,updated_at=?7
          WHERE id=?8", params![fields.parent_id,name,fields.body,fields.status,fields.priority,fields.due_at,now,key])?;
        key
    } else {
        let id = new_id(db, "projects")?;
        db.execute("INSERT INTO projects(id,parent_id,title,body,status,priority,due_at,created_at,updated_at)
          VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?8)",
          params![id,fields.parent_id,name,fields.body,fields.status,fields.priority,fields.due_at,now])?;
        id
    };
    let display_number = if number.is_empty() {
        db.query_row("SELECT number FROM projects WHERE id=?1", [key], |r| {
            r.get::<_, Option<String>>(0)
        })?
        .unwrap_or_else(|| format!("NX-{:09X}", key & 0xF_FFFF_FFFF))
    } else {
        number.to_string()
    };
    let duplicate: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE number=?1 AND id<>?2)",
        params![display_number, key],
        |r| r.get(0),
    )?;
    if duplicate {
        return Err(invalid(
            "Проект с таким номером уже существует. Выберите другой номер.",
        ));
    }
    db.execute(
        "UPDATE projects SET number=?1 WHERE id=?2",
        params![display_number, key],
    )?;
    record(
        db,
        "project",
        key,
        name,
        if id.is_some() {
            "Изменён"
        } else {
            "Создан"
        },
        now,
    )?;
    Ok(key)
}

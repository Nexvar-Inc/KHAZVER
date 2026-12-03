use rusqlite::Row;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DocumentInput {
    pub title: String,
    pub body: String,
    pub category: String,
    pub tags: String,
    pub favorite: bool,
    pub pinned: bool,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    pub id: i64,
    pub kind: String,
    #[serde(flatten)]
    pub fields: DocumentInput,
    pub state: String,
    pub revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

pub(crate) fn document(row: &Row<'_>) -> rusqlite::Result<Document> {
    Ok(Document {
        id: row.get("id")?,
        kind: row.get("kind")?,
        fields: DocumentInput {
            title: row.get("title")?,
            body: row.get("body")?,
            category: row.get("category")?,
            tags: row.get("tags")?,
            favorite: row.get("favorite")?,
            pinned: row.get("pinned")?,
            color: row.get("color")?,
        },
        state: row.get("state")?,
        revision: row.get("revision")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub id: i64,
    pub changed_at: i64,
    pub snapshot: Document,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInput {
    pub number: String,
    pub parent_id: Option<i64>,
    pub title: String,
    pub body: String,
    pub status: String,
    pub priority: String,
    pub due_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: i64,
    #[serde(flatten)]
    pub fields: ProjectInput,
    pub archived: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub task_count: i64,
    pub done_count: i64,
}

pub(crate) const PROJECT_ROWS: &str = "
    SELECT p.*,coalesce(progress.total,0) task_count,coalesce(progress.done,0) done_count
    FROM projects p
    LEFT JOIN (
      SELECT project_id,count(*) total,sum(status='done') done FROM tasks t
      WHERE NOT EXISTS (SELECT 1 FROM tasks c WHERE c.project_id=t.project_id AND c.parent_id=t.id)
      GROUP BY project_id
    ) progress ON progress.project_id=p.id";

pub(crate) fn project(row: &Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row.get("id")?,
        fields: ProjectInput {
            number: row.get::<_, Option<String>>("number")?.unwrap_or_default(),
            parent_id: row.get("parent_id")?,
            title: row.get("title")?,
            body: row.get("body")?,
            status: row.get("status")?,
            priority: row.get("priority")?,
            due_at: row.get("due_at")?,
        },
        archived: row.get("archived")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        task_count: row.get("task_count")?,
        done_count: row.get("done_count")?,
    })
}

#[derive(Debug, Serialize)]
pub struct Stage {
    pub id: i64,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskInput {
    pub project_id: i64,
    pub parent_id: Option<i64>,
    pub stage_id: Option<i64>,
    pub title: String,
    pub body: String,
    pub status: String,
    pub priority: String,
    pub due_at: Option<i64>,
    pub dependencies: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: i64,
    #[serde(flatten)]
    pub fields: TaskInput,
}

pub(crate) fn task(row: &Row<'_>) -> rusqlite::Result<Task> {
    let raw: Option<String> = row.get("requirements")?;
    Ok(Task {
        id: row.get("id")?,
        fields: TaskInput {
            project_id: row.get("project_id")?,
            parent_id: row.get("parent_id")?,
            stage_id: row.get("stage_id")?,
            title: row.get("title")?,
            body: row.get("body")?,
            status: row.get("status")?,
            priority: row.get("priority")?,
            due_at: row.get("due_at")?,
            dependencies: raw
                .unwrap_or_default()
                .split(',')
                .filter_map(|item| item.parse().ok())
                .collect(),
        },
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdeaInput {
    pub title: String,
    pub body: String,
    pub category: String,
    pub priority: String,
    pub project_id: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Idea {
    pub id: i64,
    #[serde(flatten)]
    pub fields: IdeaInput,
    pub converted_project_id: Option<i64>,
    pub archived: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

pub(crate) fn idea(row: &Row<'_>) -> rusqlite::Result<Idea> {
    Ok(Idea {
        id: row.get("id")?,
        fields: IdeaInput {
            title: row.get("title")?,
            body: row.get("body")?,
            category: row.get("category")?,
            priority: row.get("priority")?,
            project_id: row.get("project_id")?,
        },
        converted_project_id: row.get("converted_project_id")?,
        archived: row.get("archived")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderInput {
    pub title: String,
    pub body: String,
    pub priority: String,
    pub anchor_at: i64,
    pub repeat: String,
    pub interval_minutes: Option<i64>,
    pub document_id: Option<i64>,
    pub project_id: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: i64,
    #[serde(flatten)]
    pub fields: ReminderInput,
    pub next_at: Option<i64>,
    pub archived: bool,
    pub created_at: i64,
}

pub(crate) fn reminder(row: &Row<'_>) -> rusqlite::Result<Reminder> {
    Ok(Reminder {
        id: row.get("id")?,
        fields: ReminderInput {
            title: row.get("title")?,
            body: row.get("body")?,
            priority: row.get("priority")?,
            anchor_at: row.get("anchor_at")?,
            repeat: row.get("repeat")?,
            interval_minutes: row.get("interval_minutes")?,
            document_id: row.get("document_id")?,
            project_id: row.get("project_id")?,
        },
        next_at: row.get("next_at")?,
        archived: row.get("archived")?,
        created_at: row.get("created_at")?,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    pub id: i64,
    pub reminder_id: i64,
    pub title: String,
    pub body: String,
    pub priority: String,
    pub due_at: i64,
    pub notify_at: i64,
    pub sent_at: Option<i64>,
}

pub(crate) fn alert(row: &Row<'_>) -> rusqlite::Result<Alert> {
    Ok(Alert {
        id: row.get("id")?,
        reminder_id: row.get("reminder_id")?,
        title: row.get("title")?,
        body: row.get("body")?,
        priority: row.get("priority")?,
        due_at: row.get("due_at")?,
        notify_at: row.get("notify_at")?,
        sent_at: row.get("sent_at")?,
    })
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: i64,
    pub name: String,
    pub size: i64,
    pub(crate) file_key: String,
    pub created_at: i64,
}

pub(crate) fn attachment(row: &Row<'_>) -> rusqlite::Result<Attachment> {
    Ok(Attachment {
        id: row.get("id")?,
        name: row.get("name")?,
        size: row.get("size")?,
        file_key: row.get("file_key")?,
        created_at: row.get("created_at")?,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub id: i64,
    pub entity: String,
    pub entity_id: i64,
    pub title: String,
    pub action: String,
    pub at: i64,
}

pub(crate) fn activity(row: &Row<'_>) -> rusqlite::Result<Activity> {
    Ok(Activity {
        id: row.get("id")?,
        entity: row.get("entity")?,
        entity_id: row.get("entity_id")?,
        title: row.get("title")?,
        action: row.get("action")?,
        at: row.get("at")?,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DueTask {
    pub id: i64,
    pub project_id: i64,
    pub project_title: String,
    pub title: String,
    pub due_at: i64,
}

pub(crate) fn due_task(row: &Row<'_>) -> rusqlite::Result<DueTask> {
    Ok(DueTask {
        id: row.get("id")?,
        project_id: row.get("project_id")?,
        project_title: row.get("project_title")?,
        title: row.get("title")?,
        due_at: row.get("due_at")?,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub active_projects: i64,
    pub notes: i64,
    pub upcoming_count: i64,
    pub overdue_count: i64,
    pub upcoming: Vec<Reminder>,
    pub overdue: Vec<DueTask>,
    pub activity: Vec<Activity>,
    pub new_ideas: Vec<Idea>,
}

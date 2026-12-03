CREATE TABLE documents (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL CHECK (kind IN ('note','knowledge')),
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  category TEXT NOT NULL DEFAULT '',
  tags TEXT NOT NULL DEFAULT '',
  favorite INTEGER NOT NULL DEFAULT 0,
  pinned INTEGER NOT NULL DEFAULT 0,
  color TEXT NOT NULL DEFAULT 'none',
  state TEXT NOT NULL DEFAULT 'active' CHECK (state IN ('active','archived','deleted')),
  revision INTEGER NOT NULL DEFAULT 1,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE INDEX documents_by_section ON documents(kind,state,pinned DESC,updated_at DESC);
CREATE TABLE document_history (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  document_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
  snapshot TEXT NOT NULL,
  changed_at INTEGER NOT NULL
);
CREATE INDEX document_history_by_document ON document_history(document_id,id DESC);

CREATE TABLE projects (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  number TEXT UNIQUE,
  parent_id INTEGER REFERENCES projects(id),
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('planned','active','paused','done')),
  priority TEXT NOT NULL CHECK (priority IN ('low','normal','high','urgent')),
  due_at INTEGER,
  archived INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE INDEX projects_by_parent ON projects(parent_id);
CREATE TABLE project_notes (
  project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  document_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
  PRIMARY KEY (project_id,document_id)
);
CREATE TABLE stages (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  title TEXT NOT NULL
);
CREATE TABLE tasks (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  parent_id INTEGER REFERENCES tasks(id),
  stage_id INTEGER REFERENCES stages(id) ON DELETE SET NULL,
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('todo','doing','done')),
  priority TEXT NOT NULL CHECK (priority IN ('low','normal','high','urgent')),
  due_at INTEGER,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE INDEX tasks_by_project ON tasks(project_id,parent_id);
CREATE INDEX tasks_by_due_date ON tasks(due_at) WHERE status <> 'done';
CREATE TABLE task_dependencies (
  task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  prerequisite_id INTEGER NOT NULL REFERENCES tasks(id),
  PRIMARY KEY (task_id,prerequisite_id),
  CHECK (task_id <> prerequisite_id)
);

CREATE TABLE ideas (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  category TEXT NOT NULL,
  priority TEXT NOT NULL CHECK (priority IN ('low','normal','high','urgent')),
  project_id INTEGER REFERENCES projects(id),
  converted_project_id INTEGER REFERENCES projects(id),
  archived INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE TABLE reminders (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  priority TEXT NOT NULL CHECK (priority IN ('low','normal','high','urgent')),
  anchor_at INTEGER NOT NULL,
  next_at INTEGER,
  repeat TEXT NOT NULL CHECK (repeat IN ('once','daily','weekly','monthly','interval')),
  interval_minutes INTEGER,
  document_id INTEGER REFERENCES documents(id),
  project_id INTEGER REFERENCES projects(id),
  archived INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  CHECK (document_id IS NULL OR project_id IS NULL),
  CHECK ((repeat='interval' AND interval_minutes BETWEEN 1 AND 525600)
      OR (repeat<>'interval' AND interval_minutes IS NULL))
);
CREATE INDEX reminders_by_time ON reminders(next_at) WHERE archived=0;
CREATE TABLE reminder_alerts (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  reminder_id INTEGER NOT NULL REFERENCES reminders(id) ON DELETE CASCADE,
  due_at INTEGER NOT NULL,
  notify_at INTEGER NOT NULL,
  sent_at INTEGER,
  seen INTEGER NOT NULL DEFAULT 0,
  UNIQUE (reminder_id,due_at)
);
CREATE INDEX alerts_pending ON reminder_alerts(notify_at) WHERE seen=0 AND sent_at IS NULL;

CREATE TABLE attachments (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  document_id INTEGER REFERENCES documents(id) ON DELETE CASCADE,
  project_id INTEGER REFERENCES projects(id) ON DELETE CASCADE,
  file_key TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  size INTEGER NOT NULL CHECK (size >= 0),
  created_at INTEGER NOT NULL,
  CHECK ((document_id IS NULL) <> (project_id IS NULL))
);
CREATE INDEX attachments_by_document ON attachments(document_id);
CREATE INDEX attachments_by_project ON attachments(project_id);

CREATE TABLE journal (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  entity TEXT NOT NULL,
  entity_id INTEGER NOT NULL,
  title TEXT NOT NULL,
  action TEXT NOT NULL,
  at INTEGER NOT NULL
);
CREATE INDEX journal_by_entity ON journal(entity,entity_id,id DESC);

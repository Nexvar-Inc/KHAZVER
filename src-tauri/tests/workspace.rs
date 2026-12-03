use chrono::{Datelike, Local, TimeZone};
use nexus_workspace::{
    Owner, Store,
    model::{DocumentInput, IdeaInput, ProjectInput, ReminderInput, TaskInput},
};
use std::fs;

fn note(title: &str, text: &str) -> DocumentInput {
    DocumentInput {
        title: title.into(),
        body: text.into(),
        category: "Эксперименты".into(),
        tags: "датчики, стенд".into(),
        favorite: true,
        pinned: true,
        color: "red".into(),
    }
}

fn project(title: &str, parent_id: Option<i64>) -> ProjectInput {
    ProjectInput {
        title: title.into(),
        number: String::new(),
        body: "Рабочий стенд".into(),
        parent_id,
        priority: "high".into(),
        status: "active".into(),
        due_at: None,
    }
}

fn task(project_id: i64, title: &str, parent_id: Option<i64>, dependencies: Vec<i64>) -> TaskInput {
    TaskInput {
        project_id,
        title: title.into(),
        parent_id,
        dependencies,
        stage_id: None,
        status: "todo".into(),
        priority: "normal".into(),
        body: String::new(),
        due_at: Some(1_770_000_000_000),
    }
}

fn reminder(at: i64, repeat: &str, interval_minutes: Option<i64>) -> ReminderInput {
    ReminderInput {
        title: "Проверить журнал".into(),
        body: String::new(),
        priority: "normal".into(),
        anchor_at: at,
        repeat: repeat.into(),
        interval_minutes,
        document_id: None,
        project_id: None,
    }
}

#[test]
fn document_history_trash_and_restart() {
    let config = tempfile::tempdir().unwrap();
    let store = Store::open(config.path()).unwrap();
    let first = store
        .create_document("note", note("Стенд", "# Протокол\n- [ ] Проверка"))
        .unwrap();
    let next = store
        .save_document(first.id, first.revision, note("Стенд", "Обновление"))
        .unwrap();
    assert!(
        store
            .save_document(first.id, first.revision, note("Конфликт", "Другой текст"))
            .is_err()
    );
    assert_eq!(store.document(first.id).unwrap().revision, next.revision);
    let history = store.document_history(first.id).unwrap();
    assert_eq!(history[0].snapshot.fields.body, first.fields.body);
    store
        .restore_document_version(first.id, history[0].id)
        .unwrap();
    store.document_state(first.id, "archived").unwrap();
    assert_eq!(store.documents("note", "archived", "").unwrap().len(), 1);
    store.document_state(first.id, "deleted").unwrap();
    assert_eq!(store.dashboard().unwrap().notes, 0);
    assert_eq!(store.documents("note", "deleted", "").unwrap().len(), 1);
    store.document_state(first.id, "active").unwrap();
    drop(store);
    let reopened = Store::open(config.path()).unwrap();
    assert_eq!(reopened.document(first.id).unwrap().fields, first.fields);
    assert_eq!(reopened.dashboard().unwrap().notes, 1);
}

#[test]
fn knowledge_search_uses_fts5_and_tracks_changes() {
    let config = tempfile::tempdir().unwrap();
    let store = Store::open(config.path()).unwrap();
    let article = store
        .create_document(
            "knowledge",
            note("Сводка", "Микропроцессор температура шины"),
        )
        .unwrap();
    store
        .create_document(
            "note",
            note("Ещё данные", "Микропроцессор температура шины"),
        )
        .unwrap();
    let found = store
        .search_knowledge("МИКРОПРОЦЕСС темпер\u{0430}")
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, article.id);
    assert_eq!(store.search_knowledge("датчик").unwrap().len(), 1);
    store
        .save_document(
            article.id,
            article.revision,
            note("Сводка", "Шаговый привод"),
        )
        .unwrap();
    assert!(store.search_knowledge("МИКРОПРОЦЕСС").unwrap().is_empty());
    assert_eq!(store.search_knowledge("«шагов»").unwrap().len(), 1);
    store.document_state(article.id, "archived").unwrap();
    assert!(store.search_knowledge("шагов").unwrap().is_empty());
}

#[test]
fn projects_validate_tree_and_dependencies_and_convert_ideas_once() {
    let config = tempfile::tempdir().unwrap();
    let store = Store::open(config.path()).unwrap();
    let parent = store.save_project(None, project("Плата", None)).unwrap();
    let child = store
        .save_project(None, project("Корпус", Some(parent.id)))
        .unwrap();
    assert!(
        store
            .save_project(Some(parent.id), project("Плата", Some(child.id)))
            .is_err()
    );
    store.save_stage(parent.id, None, "Прототип").unwrap();
    let stage_id = store.project_detail(parent.id).unwrap().stages[0].id;
    let mut first_task = task(parent.id, "Закупить детали", None, vec![]);
    first_task.stage_id = Some(stage_id);
    let parts = store.save_task(None, first_task.clone()).unwrap();
    let mut second_task = task(parent.id, "Собрать узел", None, vec![parts]);
    let assembly = store.save_task(None, second_task.clone()).unwrap();
    let subtasks = task(parent.id, "Спаять", Some(assembly), vec![]);
    let solder = store.save_task(None, subtasks.clone()).unwrap();
    second_task.status = "done".into();
    assert!(
        store
            .save_task(Some(assembly), second_task.clone())
            .is_err()
    );
    first_task.dependencies.push(assembly);
    assert!(store.save_task(Some(parts), first_task.clone()).is_err());
    first_task.dependencies.clear();
    first_task.status = "done".into();
    store.save_task(Some(parts), first_task).unwrap();
    store
        .save_task(
            Some(solder),
            TaskInput {
                status: "done".into(),
                ..subtasks
            },
        )
        .unwrap();
    store.save_task(Some(assembly), second_task).unwrap();
    assert_eq!(
        store.project_detail(parent.id).unwrap().project.done_count,
        2
    );
    let doc = store
        .create_document("note", note("Схема", "Распиновка"))
        .unwrap();
    store.link_project_note(parent.id, doc.id, true).unwrap();
    assert_eq!(store.project_detail(parent.id).unwrap().notes[0].id, doc.id);
    let idea = store
        .save_idea(
            None,
            IdeaInput {
                title: "Держатель".into(),
                body: "Описание".into(),
                category: "Печать".into(),
                priority: "low".into(),
                project_id: Some(parent.id),
            },
        )
        .unwrap();
    let converted = store.convert_idea(idea).unwrap();
    assert_eq!(store.convert_idea(idea).unwrap(), converted);
    assert_eq!(store.projects(false).unwrap().len(), 3);
}

#[test]
fn reminders_catch_up_after_restart_and_snooze_independently() {
    let config = tempfile::tempdir().unwrap();
    let at = chrono::Utc::now().timestamp_millis();
    let store = Store::open(config.path()).unwrap();
    let once = store
        .save_reminder(None, reminder(at - 120_000, "once", None))
        .unwrap();
    let recurring = store
        .save_reminder(None, reminder(at - 950_000, "interval", Some(10)))
        .unwrap();
    drop(store);
    let store = Store::open(config.path()).unwrap();
    let due = store.due_alerts(at).unwrap();
    assert_eq!(due.len(), 2);
    let first = due.iter().find(|a| a.reminder_id == once).unwrap();
    for item in &due {
        store.mark_alert_sent(item.id, item.notify_at, at).unwrap();
    }
    assert!(store.due_alerts(at).unwrap().is_empty());
    store.resolve_alert(first.id, Some(5)).unwrap();
    assert!(store.due_alerts(at + 30_000).unwrap().is_empty());
    let future = store.due_alerts(at + 360_000).unwrap();
    assert_eq!(future.len(), 2);
    assert!(
        future
            .iter()
            .any(|a| a.id == first.id && a.reminder_id == once)
    );
    assert!(
        store
            .alerts()
            .unwrap()
            .iter()
            .any(|a| a.reminder_id == recurring)
    );
}

#[test]
fn monthly_recurrence_keeps_original_day_and_calendar_repeats_catch_up() {
    let config = tempfile::tempdir().unwrap();
    let store = Store::open(config.path()).unwrap();
    let local = |y, m, d, h| {
        Local
            .with_ymd_and_hms(y, m, d, h, 0, 0)
            .single()
            .unwrap()
            .timestamp_millis()
    };
    let monthly = store
        .save_reminder(None, reminder(local(2026, 1, 31, 10), "monthly", None))
        .unwrap();
    let daily = store
        .save_reminder(None, reminder(local(2026, 2, 20, 10), "daily", None))
        .unwrap();
    let weekly = store
        .save_reminder(None, reminder(local(2026, 2, 20, 10), "weekly", None))
        .unwrap();
    store.due_alerts(local(2026, 2, 27, 11)).unwrap();
    let current = store.reminders(false).unwrap();
    let due = |id| current.iter().find(|item| item.id == id).unwrap().next_at;
    assert_eq!(due(monthly), Some(local(2026, 2, 28, 10)));
    assert_eq!(due(daily), Some(local(2026, 2, 28, 10)));
    assert_eq!(due(weekly), Some(local(2026, 3, 6, 10)));
    store.due_alerts(local(2026, 3, 1, 11)).unwrap();
    let future = store
        .reminders(false)
        .unwrap()
        .into_iter()
        .find(|item| item.id == monthly)
        .unwrap();
    let arrival = Local
        .timestamp_millis_opt(future.next_at.unwrap())
        .single()
        .unwrap();
    assert_eq!((arrival.month(), arrival.day()), (3, 31));
}

#[test]
fn backup_json_and_move_preserve_data_and_attachments() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let config = root.join("config");
    let store = Store::open(&config).unwrap();
    let doc = store
        .create_document("note", note("Руна", "Вложение"))
        .unwrap();
    let png = root.join("проверка.png");
    fs::write(
        &png,
        include_bytes!("../../assets/brand/generated/tray-icon.png"),
    )
    .unwrap();
    let owner = Owner::Document(doc.id);
    let image = store.add_attachment(owner, &png).unwrap();
    let markdown = format!("# Изображение\n![Руна](attachment:{})", image.id);
    let doc = store
        .save_document(doc.id, doc.revision, note("Руна", &markdown))
        .unwrap();
    assert!(
        store
            .image_data(doc.id, image.id)
            .unwrap()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    let json = root.join("экспорт.json");
    let md = root.join("export.md");
    store.export_document(doc.id, true, &json).unwrap();
    store.export_document(doc.id, false, &md).unwrap();
    assert_eq!(fs::read_to_string(&md).unwrap(), markdown);
    let imported = store.import_document("knowledge", &json).unwrap();
    let imported_attachment = &store.attachments(Owner::Document(imported.id)).unwrap()[0];
    assert_ne!(imported_attachment.id, image.id);
    assert!(
        imported
            .fields
            .body
            .ends_with(&format!("attachment:{})", imported_attachment.id))
    );
    let zipped = root.join("copy.zip");
    store.backup(&zipped).unwrap();
    store.document_state(doc.id, "deleted").unwrap();
    let old = store.settings().unwrap().active_folder;
    let broken = root.join("broken.zip");
    fs::write(&broken, b"invalid").unwrap();
    assert!(store.restore(&broken).is_err());
    assert_eq!(store.document(doc.id).unwrap().state, "deleted");
    store.restore(&zipped).unwrap();
    assert!(old.join("nexus.sqlite").is_file());
    assert_eq!(store.document(doc.id).unwrap().state, "active");
    assert_eq!(store.attachments(owner).unwrap().len(), 1);
    let destination = root.join("Данные NEXUS");
    fs::create_dir(&destination).unwrap();
    store.move_data(&destination).unwrap();
    store.set_close_to_tray(false).unwrap();
    drop(store);
    let restarted = Store::open(config).unwrap();
    assert_eq!(restarted.document(doc.id).unwrap().fields.body, markdown);
    assert!(
        restarted
            .settings()
            .unwrap()
            .data_dir
            .ends_with("Данные NEXUS")
    );
    assert!(!restarted.settings().unwrap().close_to_tray);
    let unpacked = root.join("saved.png");
    restarted.save_attachment_as(image.id, &unpacked).unwrap();
    assert_eq!(fs::read(&png).unwrap(), fs::read(&unpacked).unwrap());
}

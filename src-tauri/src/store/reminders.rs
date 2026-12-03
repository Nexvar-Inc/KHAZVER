use super::*;
use chrono::{Datelike, Days, Local, LocalResult, NaiveDate, NaiveDateTime, TimeZone};
use rusqlite::OptionalExtension;

const ALERT_ROWS: &str =
    "SELECT a.id,a.reminder_id,a.due_at,a.notify_at,a.sent_at,r.title,r.body,r.priority
    FROM reminder_alerts a JOIN reminders r ON r.id=a.reminder_id WHERE r.archived=0 AND a.seen=0";

impl Store {
    pub fn reminders(&self, archived: bool) -> Result<Vec<Reminder>> {
        rows(
            &self.lock()?.db,
            "SELECT * FROM reminders WHERE archived=?1 ORDER BY next_at IS NULL,next_at,updated_at DESC",
            [archived],
            reminder,
        )
    }

    pub fn save_reminder(&self, id: Option<i64>, fields: ReminderInput) -> Result<i64> {
        let name = title(&fields.title)?;
        checked_text(&fields.body, 24 * 1024, "Описание")?;
        choice(&fields.priority, PRIORITIES)?;
        choice(
            &fields.repeat,
            &["once", "daily", "weekly", "monthly", "interval"],
        )?;
        if !Local
            .timestamp_millis_opt(fields.anchor_at)
            .single()
            .is_some_and(|date| (1970..9999).contains(&date.year()))
        {
            return Err(invalid("Укажите корректные дату и время."));
        }
        let interval = if fields.repeat == "interval" {
            Some(
                fields
                    .interval_minutes
                    .filter(|minutes| (1..=525600).contains(minutes))
                    .ok_or_else(|| invalid("Введите интервал от 1 до 525 600 минут."))?,
            )
        } else {
            None
        };
        if fields.document_id.is_some() && fields.project_id.is_some() {
            return Err(invalid(
                "Свяжите напоминание с одним документом или проектом.",
            ));
        }
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let now = now_ms();
        let key = if let Some(id) = id {
            let prev = get_reminder(&tx, id)?;
            if prev.archived {
                return Err(invalid(
                    "Восстановите напоминание из архива перед редактированием.",
                ));
            }
            let reschedule = prev.fields.anchor_at != fields.anchor_at
                || prev.fields.repeat != fields.repeat
                || prev.fields.interval_minutes != interval;
            let next_at = if reschedule {
                Some(fields.anchor_at)
            } else {
                prev.next_at
            };
            tx.execute("UPDATE reminders SET title=?1,body=?2,priority=?3,anchor_at=?4,next_at=?5,repeat=?6,
                      interval_minutes=?7,document_id=?8,project_id=?9,updated_at=?10 WHERE id=?11",
                params![name,fields.body,fields.priority,fields.anchor_at,next_at,fields.repeat,
                    interval,fields.document_id,fields.project_id,now,id])?;
            if reschedule {
                tx.execute(
                    "UPDATE reminder_alerts SET seen=1 WHERE reminder_id=?1 AND seen=0",
                    [id],
                )?;
            }
            id
        } else {
            let id = new_id(&tx, "reminders")?;
            tx.execute("INSERT INTO reminders(id,title,body,priority,anchor_at,next_at,repeat,interval_minutes,
                     document_id,project_id,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?5,?6,?7,?8,?9,?10,?10)",
                params![id,name,fields.body,fields.priority,fields.anchor_at,fields.repeat,interval,
                    fields.document_id,fields.project_id,now])?;
            id
        };
        record(
            &tx,
            "reminder",
            key,
            name,
            if id.is_some() {
                "Изменено"
            } else {
                "Создано"
            },
            now,
        )?;
        tx.commit()?;
        Ok(key)
    }

    pub fn archive_reminder(&self, id: i64, archived: bool) -> Result<()> {
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let entry = get_reminder(&tx, id)?;
        let now = now_ms();
        tx.execute(
            "UPDATE reminders SET archived=?1,updated_at=?2 WHERE id=?3",
            params![archived, now, id],
        )?;
        record(
            &tx,
            "reminder",
            id,
            &entry.fields.title,
            if archived {
                "Архивировано"
            } else {
                "Восстановлено"
            },
            now,
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn alerts(&self) -> Result<Vec<Alert>> {
        rows(
            &self.lock()?.db,
            &format!("{ALERT_ROWS} ORDER BY a.notify_at DESC,a.id DESC"),
            [],
            alert,
        )
    }

    pub fn resolve_alert(&self, id: i64, snooze_minutes: Option<i64>) -> Result<()> {
        let db = &self.lock()?.db;
        let changed = if let Some(minutes) = snooze_minutes {
            if !(1..=10080).contains(&minutes) {
                return Err(invalid("Укажите время отсрочки от 1 минуты до 7 дней."));
            }
            db.execute(
                "UPDATE reminder_alerts SET notify_at=?1,sent_at=NULL WHERE id=?2 AND seen=0",
                params![now_ms() + 60_000 * minutes, id],
            )?
        } else {
            db.execute(
                "UPDATE reminder_alerts SET seen=1 WHERE id=?1 AND seen=0",
                [id],
            )?
        };
        if changed != 1 {
            return Err(invalid("Это уведомление уже обработано."));
        }
        Ok(())
    }

    pub fn due_alerts(&self, now: i64) -> Result<Vec<Alert>> {
        let mut current = self.lock()?;
        let tx = current.db.transaction()?;
        let due = rows(
            &tx,
            "SELECT * FROM reminders WHERE archived=0 AND next_at<=?1 ORDER BY next_at LIMIT 100",
            [now],
            reminder,
        )?;
        for item in due {
            let Some(scheduled) = item.next_at else {
                continue;
            };
            tx.execute(
                "INSERT INTO reminder_alerts(id,reminder_id,due_at,notify_at) VALUES (?1,?2,?3,?3)
                 ON CONFLICT(reminder_id,due_at)
                 DO UPDATE SET notify_at=excluded.notify_at,sent_at=NULL,seen=0",
                params![new_id(&tx, "reminder_alerts")?, item.id, scheduled],
            )?;
            tx.execute(
                "UPDATE reminders SET next_at=?1 WHERE id=?2",
                params![next_occurrence(&item.fields, now), item.id],
            )?;
        }
        let pending = rows(
            &tx,
            &format!(
                "{ALERT_ROWS} AND a.sent_at IS NULL AND a.notify_at<=?1
           ORDER BY r.priority='urgent' DESC,r.priority='high' DESC,a.notify_at LIMIT 12"
            ),
            [now],
            alert,
        )?;
        tx.commit()?;
        Ok(pending)
    }

    pub fn mark_alert_sent(&self, id: i64, notify_at: i64, now: i64) -> Result<()> {
        self.lock()?.db.execute(
            "UPDATE reminder_alerts SET sent_at=?1 WHERE id=?2 AND notify_at=?3 AND seen=0",
            params![now, id, notify_at],
        )?;
        Ok(())
    }
}

fn get_reminder(db: &Connection, id: i64) -> Result<Reminder> {
    db.query_row("SELECT * FROM reminders WHERE id=?1", [id], reminder)
        .optional()?
        .ok_or_else(|| invalid("Напоминание не найдено."))
}

fn next_occurrence(fields: &ReminderInput, now: i64) -> Option<i64> {
    if fields.repeat == "once" {
        return None;
    }
    if fields.repeat == "interval" {
        let period = 60_000 * fields.interval_minutes?;
        return Some(
            fields.anchor_at + period * ((now - fields.anchor_at).div_euclid(period).max(0) + 1),
        );
    }
    let anchor = Local.timestamp_millis_opt(fields.anchor_at).single()?;
    let current = Local.timestamp_millis_opt(now).single()?;
    let time = anchor.time();
    if fields.repeat == "monthly" {
        let month_index = |d: NaiveDate| d.year() * 12 + d.month0() as i32;
        let first = month_index(current.date_naive()).max(month_index(anchor.date_naive()));
        return (first..first + 3).find_map(|month| {
            let start_of_next = NaiveDate::from_ymd_opt(
                (month + 1).div_euclid(12),
                (month + 1).rem_euclid(12) as u32 + 1,
                1,
            )?;
            let last_day = start_of_next.pred_opt()?.day();
            let date = NaiveDate::from_ymd_opt(
                month.div_euclid(12),
                month.rem_euclid(12) as u32 + 1,
                anchor.day().min(last_day),
            )?;
            local_after(date.and_time(time), now)
        });
    }
    let step = if fields.repeat == "weekly" { 7 } else { 1 };
    let distance = (current.date_naive() - anchor.date_naive())
        .num_days()
        .max(0) as u64;
    let offset = distance / step;
    (offset..offset + 3).find_map(|n| {
        let date = anchor.date_naive().checked_add_days(Days::new(n * step))?;
        local_after(date.and_time(time), now)
    })
}

fn local_after(mut local: NaiveDateTime, now: i64) -> Option<i64> {
    for _ in 0..=180 {
        match Local.from_local_datetime(&local) {
            LocalResult::Single(time) | LocalResult::Ambiguous(time, _) => {
                return Some(time.timestamp_millis()).filter(|time| *time > now);
            }
            LocalResult::None => local += chrono::Duration::minutes(1),
        }
    }
    None
}

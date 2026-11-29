//! Sample data for tests (the mockup's tasks).

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use tablica_core::cache::Stamped;

use crate::twydo::{TaskKind, TaskRow, TwydoSnapshot};

pub fn task(uid: &str, title: &str, kind: TaskKind, due: Option<&str>, done: bool) -> TaskRow {
    TaskRow {
        uid: uid.into(),
        title: title.into(),
        kind,
        due: due.map(String::from),
        completed: done,
    }
}

/// The mockup's calm state, fetched at `now`.
pub fn sample_twydo(now: DateTime<Tz>) -> Stamped<TwydoSnapshot> {
    use TaskKind::{Checklist, Task};
    Stamped {
        data: TwydoSnapshot {
            today: now.date_naive(),
            overdue: vec![task("o1", "Wysłać umowę", Task, Some("2 days ago"), false)],
            days: [
                vec![
                    task(
                        "d1",
                        "Zgłoszenie do księgowej",
                        Task,
                        Some("Today 18:00"),
                        false,
                    ),
                    task("d2", "Zaplanować płatności", Task, Some("Today"), false),
                ],
                vec![
                    task(
                        "t1",
                        "Wystawić fakturę",
                        Task,
                        Some("Tomorrow 10:00"),
                        false,
                    ),
                    task("t2", "Zamówić kawę", Task, Some("Tomorrow"), false),
                ],
                vec![
                    task("a1", "Miesięczny bilans", Checklist, Some("Tue"), false),
                    task("a2", "Odebrać paczkę", Task, Some("Tue"), false),
                ],
            ],
            completed_today: vec![task(
                "c1",
                "Wymienić kluczyk w aucie",
                Task,
                Some("Today"),
                true,
            )],
            sync_attention: None,
        },
        fetched_at: now.with_timezone(&Utc),
    }
}

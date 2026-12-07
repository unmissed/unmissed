use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{AuditEntry, AuditEntryId, AuditKind, TeamPolicy, User, UserId};

const ENTRIES_PER_PAGE: usize = 50;

#[laravel::query]
#[derive(Clone, Serialize)]
pub struct AuditFilters {
    #[serde(skip_serializing)]
    pub before: Option<String>,
    pub person: Option<String>,
    pub kind: Option<AuditKind>,
}

#[derive(Serialize)]
struct EntryRow {
    id: AuditEntryId,
    kind: AuditKind,
    sentence: String,
    lines: Vec<String>,
    created_at: Timestamp,
}

/// Everyone who has done something, including people since removed.
#[derive(Serialize, db::FromRow)]
struct Person {
    id: UserId,
    email: String,
}

/// Admins only: the log names everyone on the team and what they did.
pub async fn index(
    Authenticated(me): Authenticated<User>,
    Query(filters): Query<AuditFilters>,
) -> laravel::Result<Page> {
    me.authorize(TeamPolicy::manage, ()).await?;

    let before = filters.before.as_deref().and_then(|id| id.parse::<AuditEntryId>().ok());
    let person = filters.person.as_deref().and_then(|id| id.parse::<UserId>().ok());
    let mut entries = AuditEntry::query()
        .when_some(before, |query, id| query.filter(AuditEntry::id.lt(id)))
        .when_some(person, |query, id| query.filter(AuditEntry::actor_id.eq(Some(id))))
        .when_some(filters.kind, |query, kind| {
            query.filter(AuditEntry::action.is_in(kind.actions()))
        })
        .order_by(AuditEntry::id.desc())
        .limit(ENTRIES_PER_PAGE as u64 + 1)
        .get()
        .await?;

    let older = if entries.len() > ENTRIES_PER_PAGE {
        entries.truncate(ENTRIES_PER_PAGE);
        entries.last().map(|entry| entry.id)
    } else {
        None
    };
    let entries: Vec<EntryRow> = entries
        .into_iter()
        .map(|entry| EntryRow {
            id: entry.id,
            kind: entry.action.kind(),
            sentence: entry.sentence(),
            lines: entry.lines(),
            created_at: entry.created_at,
        })
        .collect();
    let people = db::query!(
        "SELECT id, email FROM (
             SELECT DISTINCT ON (actor_id) actor_id AS id, actor_email AS email
             FROM audit_entries
             WHERE actor_id IS NOT NULL AND actor_email IS NOT NULL
             ORDER BY actor_id, id DESC
         ) people
         ORDER BY email"
    )
    .select_as::<Person>()
    .await?;
    let paged = filters.before.is_some();
    let keep_days = AuditEntry::KEEP_DAYS;

    Ok(inertia::render(
        "AuditLog/Index",
        props! { entries, people, filters, older, paged, keep_days },
    ))
}

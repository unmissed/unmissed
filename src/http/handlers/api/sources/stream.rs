use std::collections::VecDeque;
use std::fmt;
use std::str::FromStr;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use laravel::db;
use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use laravel::str::{self, Uuid};
use laravel::task;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::Serialize;

use crate::actions::actor::{Actor, Via};
use crate::actions::oauth::clients;
use crate::models::{
    ApiToken, OauthGrant, OauthToken, Role, Scope, Source, SourceId, TeamPolicy, TokenKind, User, Webhook, WebhookId,
};

// Bodies can be up to 25 MB each, so a catch-up never holds more than a few in memory...
const BATCH: u64 = 10;
/// How often, in seconds, the stream checks that the client and its token are still there.
const CHECK_EVERY: i64 = 15;
/// How far back a CLI resuming with `?after=` is sent webhooks below `after` again. It skips any
/// it handled in the last two minutes, so none of these reach the app twice.
const RESEND_SECONDS: i64 = 60;
/// More open transactions than Postgres allows connections, with room to spare.
const MAX_OPEN: usize = 5_000;
/// Marks the ID `ready` names as where a stream started, rather than a webhook's.
const STARTED_MARK: u128 = 0x2e57;
const STARTED_XMAX: u128 = (1 << 48) - 1;
/// How far before the stream started that ID sorts, so a webhook whose ID was made a moment
/// before the start but that the stream still sends sorts after it.
const STARTED_EARLY_MS: u128 = 60_000;
const INVALID_CURSOR: &str = "That isn't a cursor this server gave out. Leave it out to listen from now on.";

#[laravel::query]
pub struct StreamFrom {
    /// Picks up exactly where an earlier stream left off: the `cursor` of the last webhook it got.
    pub cursor: Option<String>,
    /// Picks up after this webhook, so a reconnecting CLI misses nothing...
    pub after: Option<String>,
}

#[derive(Serialize)]
pub struct StreamedWebhook {
    pub id: WebhookId,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub rejection: Option<String>,
    pub duplicate_of: Option<WebhookId>,
    pub created_at: Timestamp,
    /// Where to pick up once this webhook is handled, or none while catching up after `?after=`.
    pub cursor: Option<String>,
}

impl StreamedWebhook {
    pub fn new(webhook: Webhook, cursor: Option<String>) -> Self {
        Self {
            id: webhook.id,
            headers: webhook.header_pairs(),
            body: STANDARD.encode(&webhook.body),
            method: webhook.method,
            rejection: webhook.rejection,
            duplicate_of: webhook.duplicate_of,
            created_at: webhook.created_at,
            cursor,
        }
    }
}

/// Which transactions Postgres counted as committed when it took a snapshot (a `pg_snapshot`):
/// every one below `xmin`, none from `xmax` on, and those between except the ones still `open`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    xmin: u64,
    xmax: u64,
    open: Vec<u64>,
}

impl Snapshot {
    pub async fn now() -> laravel::Result<Self> {
        let text = db::query!("SELECT pg_current_snapshot()::text")
            .scalar::<String>()
            .await?
            .unwrap_or_default();

        text.parse()
            .map_err(|_| laravel::Error::msg(format!("Postgres gave an unreadable snapshot: {text}")))
    }

    /// Every transaction before `xid` and none after.
    fn before(xid: u64) -> Self {
        Self {
            xmin: xid,
            xmax: xid,
            open: Vec::new(),
        }
    }

    /// The open transactions as a Postgres array.
    fn open_array(&self) -> String {
        format!("{{{}}}", join(&self.open))
    }
}

impl fmt::Display for Snapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.xmin, self.xmax, join(&self.open))
    }
}

impl FromStr for Snapshot {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let mut parts = text.split(':');
        let (Some(xmin), Some(xmax), Some(open), None) = (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(());
        };
        let xmin: u64 = xmin.parse().map_err(|_| ())?;
        let xmax: u64 = xmax.parse().map_err(|_| ())?;
        let open = match open {
            "" => Vec::new(),
            open => open
                .split(',')
                .map(|xid| xid.parse::<u64>().map_err(|_| ()))
                .collect::<Result<Vec<_>, _>>()?,
        };
        let in_order = open.windows(2).all(|pair| pair[0] < pair[1]);
        let in_range = open.iter().all(|xid| (xmin..xmax).contains(xid));
        // Postgres takes no snapshot with an `xmin` of 0.
        if xmin == 0 || xmin > xmax || !in_order || !in_range || open.len() > MAX_OPEN {
            return Err(());
        }

        Ok(Self { xmin, xmax, open })
    }
}

fn join(xids: &[u64]) -> String {
    xids.iter().map(u64::to_string).collect::<Vec<_>>().join(",")
}

/// Where a stream is in a source's webhooks, by commit rather than by ID.
///
/// IDs are made before an insert commits, so a webhook can commit after one with a higher ID. The
/// stream sends in rounds instead: each takes a snapshot and sends the webhooks it sees that the
/// last round's didn't. A webhook whose transaction is still open stays out of every snapshot
/// until it commits, however long that takes, and the next round sends it.
pub struct Cursor {
    /// Every webhook this snapshot sees was sent, or came before the stream started.
    seen: Snapshot,
    round: Option<Round>,
    /// What a CLI that resumed with `?after=` gets before the first round.
    catch_up: Option<CatchUp>,
}

/// The webhooks `target` sees and `seen` doesn't, sent in transaction order, up to `last`.
struct Round {
    target: Snapshot,
    last: Option<(u64, WebhookId)>,
}

/// Of the webhooks `seen` sees: the recent ones below `after` that may have committed after the
/// CLI got `after`, then every one above it, in ID order.
struct CatchUp {
    late: VecDeque<WebhookId>,
    after: WebhookId,
}

#[derive(db::FromRow)]
struct Pending {
    id: WebhookId,
    txid: String,
}

impl Cursor {
    /// A stream that sends every webhook committed after `now`.
    pub fn starting_at(now: Snapshot) -> Self {
        Self {
            seen: now,
            round: None,
            catch_up: None,
        }
    }

    /// Picks up for a CLI that only says the highest webhook ID it has seen, `after`.
    ///
    /// A webhook below `after` that the CLI never got hadn't committed when `after` was inserted,
    /// or came after it in the same round. The recent ones like that are sent again, and the CLI
    /// skips the ones it has. Only one already committed when `after`'s insert began and yet from
    /// before the stream started can't be told apart. The ID `ready` named says exactly where that
    /// stream started instead.
    pub async fn resume_after(source_id: SourceId, after: WebhookId, now: Snapshot) -> laravel::Result<Self> {
        if let Some(xmax) = started_from(after).filter(|xmax| (1..=now.xmax).contains(xmax)) {
            return Ok(Self::starting_at(Snapshot::before(xmax)));
        }

        // A webhook from before commits were tracked, or one deleted since, has no snapshot, so
        // every recent one below it goes again.
        let since = laravel::now().timestamp().minus(RESEND_SECONDS.seconds());
        let seen = now.to_string();
        let late = db::query!(
            "SELECT w.id FROM webhooks w
             LEFT JOIN webhooks had ON had.source_id = {source_id} AND had.id = {after}
             WHERE w.source_id = {source_id} AND w.created_at > {since} AND w.id < {after}
               AND (had.snapshot IS NULL OR w.txid > had.txid OR NOT pg_visible_in_snapshot(w.txid, had.snapshot))
               AND (w.txid IS NULL OR pg_visible_in_snapshot(w.txid, {seen}::text::pg_snapshot))
             ORDER BY w.id"
        )
        .select_as::<WebhookId>()
        .await?;

        Ok(Self {
            seen: now,
            round: None,
            catch_up: Some(CatchUp {
                late: late.into(),
                after,
            }),
        })
    }

    /// Whether this cursor is from transactions Postgres hasn't reached, like one given out before
    /// the database was restored from a dump. It would send nothing until they were.
    pub fn is_ahead_of(&self, now: &Snapshot) -> bool {
        let target = self.round.as_ref().map(|round| &round.target);

        [Some(&self.seen), target]
            .into_iter()
            .flatten()
            .any(|snapshot| snapshot.xmax > now.xmax)
    }

    /// An ID for `ready` that a CLI can send back as `?after=` until it sees a webhook with a higher
    /// one. It sorts below the webhooks this stream sends, and holds where this stream started, so
    /// resuming from it sends nothing older.
    pub fn started_id(&self) -> WebhookId {
        let millis = (str::uuid7().as_u128() >> 80).saturating_sub(STARTED_EARLY_MS);
        let started =
            millis << 80 | 0x7 << 76 | 0b10 << 62 | STARTED_MARK << 48 | (self.seen.xmax as u128 & STARTED_XMAX);

        WebhookId::from_uuid(Uuid::from_u128(started))
    }

    /// The next webhooks to send, at most `BATCH`, each with the cursor to pick up from once it's
    /// handled. `now` is a snapshot taken just before. The second value says whether more are ready.
    pub async fn next(
        &mut self,
        source_id: SourceId,
        now: Snapshot,
    ) -> laravel::Result<(Vec<(Webhook, Option<String>)>, bool)> {
        if self.catch_up.is_some() {
            let webhooks = self.catch_up(source_id).await?;
            return Ok((webhooks.into_iter().map(|webhook| (webhook, None)).collect(), true));
        }

        let mut round = self.round.take().unwrap_or(Round {
            target: now,
            last: None,
        });
        let xmax = self.seen.xmax.to_string();
        let open = self.seen.open_array();
        let target = round.target.to_string();
        let (last_txid, last_id) = match round.last {
            Some((txid, id)) => (txid.to_string(), id),
            None => ("0".to_owned(), WebhookId::from_uuid(Uuid::nil())),
        };

        // `seen` hides a webhook exactly when its transaction was still open or yet to start.
        let pending = db::query!(
            "SELECT id, txid::text AS txid FROM webhooks
             WHERE source_id = {source_id}
               AND (txid >= {xmax}::text::xid8 OR txid = ANY({open}::text::xid8[]))
               AND pg_visible_in_snapshot(txid, {target}::text::pg_snapshot)
               AND (txid, id) > ({last_txid}::text::xid8, {last_id})
             ORDER BY txid, id
             LIMIT {BATCH}"
        )
        .select_as::<Pending>()
        .await?;
        let more = pending.len() as u64 == BATCH;

        let mut webhooks = load(pending.iter().map(|row| row.id).collect())
            .await?
            .into_iter()
            .peekable();
        let mut sent = Vec::with_capacity(pending.len());
        for (index, row) in pending.iter().enumerate() {
            let last = (parse_xid(&row.txid)?, row.id);
            round.last = Some(last);
            let finished = !more && index + 1 == pending.len();
            let cursor = match finished {
                true => token(&round.target, None),
                false => token(&self.seen, Some((&round.target, last))),
            };
            // One deleted since, by retention or by hand, isn't there to send.
            if let Some(webhook) = webhooks.next_if(|webhook| webhook.id == row.id) {
                sent.push((webhook, Some(cursor)));
            }
        }

        match more {
            true => self.round = Some(round),
            false => self.seen = round.target,
        }

        Ok((sent, more))
    }

    async fn catch_up(&mut self, source_id: SourceId) -> laravel::Result<Vec<Webhook>> {
        let Some(catch_up) = &mut self.catch_up else {
            return Ok(Vec::new());
        };
        if !catch_up.late.is_empty() {
            let count = catch_up.late.len().min(BATCH as usize);
            return load(catch_up.late.drain(..count).collect()).await;
        }

        let after = catch_up.after;
        let seen = self.seen.to_string();
        let ids = db::query!(
            "SELECT id FROM webhooks
             WHERE source_id = {source_id} AND id > {after}
               AND (txid IS NULL OR pg_visible_in_snapshot(txid, {seen}::text::pg_snapshot))
             ORDER BY id
             LIMIT {BATCH}"
        )
        .select_as::<WebhookId>()
        .await?;
        match ids.last() {
            Some(last) if ids.len() as u64 == BATCH => catch_up.after = *last,
            _ => self.catch_up = None,
        }

        load(ids).await
    }
}

impl FromStr for Cursor {
    type Err = &'static str;

    fn from_str(cursor: &str) -> Result<Self, Self::Err> {
        const INVALID: &str = INVALID_CURSOR;

        let text = (cursor.len() <= 256 * 1024)
            .then(|| URL_SAFE_NO_PAD.decode(cursor).ok())
            .flatten()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or(INVALID)?;
        let snapshot = |text: &str| text.parse::<Snapshot>().map_err(|_| INVALID);

        match text.split('/').collect::<Vec<_>>()[..] {
            [seen] => Ok(Self::starting_at(snapshot(seen)?)),
            [seen, target, txid, id] => Ok(Self {
                seen: snapshot(seen)?,
                round: Some(Round {
                    target: snapshot(target)?,
                    last: Some((
                        txid.parse().map_err(|_| INVALID)?,
                        WebhookId::from_uuid(id.parse().map_err(|_| INVALID)?),
                    )),
                }),
                catch_up: None,
            }),
            _ => Err(INVALID),
        }
    }
}

/// A cursor: everything `seen` sees, then the round towards `target` up to its `last` webhook.
fn token(seen: &Snapshot, round: Option<(&Snapshot, (u64, WebhookId))>) -> String {
    let text = match round {
        Some((target, (txid, id))) => format!("{seen}/{target}/{txid}/{}", id.uuid()),
        None => seen.to_string(),
    };

    URL_SAFE_NO_PAD.encode(text)
}

/// The webhooks with these IDs, in the same order, leaving out any deleted since.
async fn load(ids: Vec<WebhookId>) -> laravel::Result<Vec<Webhook>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut webhooks = Webhook::query().filter(Webhook::id.is_in(ids.clone())).get().await?;

    Ok(ids
        .iter()
        .filter_map(|id| {
            let at = webhooks.iter().position(|webhook| webhook.id == *id)?;
            Some(webhooks.swap_remove(at))
        })
        .collect())
}

/// Where the stream whose `ready` named `id` started, if `id` is one of those.
fn started_from(id: WebhookId) -> Option<u64> {
    let bits = id.uuid().as_u128();
    let marked = bits >> 64 & 0xffff == 0x7000 && bits >> 62 & 0b11 == 0b10 && bits >> 48 & 0x3fff == STARTED_MARK;

    marked.then_some((bits & STARTED_XMAX) as u64)
}

fn parse_xid(xid: &str) -> laravel::Result<u64> {
    xid.parse()
        .map_err(|_| laravel::Error::msg(format!("Postgres gave an unreadable transaction ID: {xid}")))
}

/// Whether the stream's token still works, for someone who may still listen. An app's access token
/// expires within the hour, and the app reconnects with a fresh one.
async fn still_listening(via: &Via, token_hash: &str) -> laravel::Result<bool> {
    let user_id = match via {
        Via::OauthClient { id, .. } => {
            let current = OauthToken::query()
                .filter(OauthToken::token_hash.eq(token_hash))
                .filter(OauthToken::kind.eq(TokenKind::Access))
                .filter(OauthToken::expires_at.gt(laravel::now().timestamp()))
                .exists()
                .await?;
            match OauthGrant::find(*id).await? {
                Some(grant) if current && grant.scope == Scope::Write => grant.user_id,
                _ => return Ok(false),
            }
        }
        _ => match ApiToken::first_where(ApiToken::token_hash.eq(token_hash)).await? {
            Some(token) => token.user_id,
            None => return Ok(false),
        },
    };

    User::query()
        .filter(User::id.eq(user_id))
        .filter(User::role.ne(Role::Viewer))
        .exists()
        .await
}

/// Streams webhooks to the `unmissed listen` CLI as they arrive.
pub async fn show(
    me: Actor,
    source: Source,
    Query(from): Query<StreamFrom>,
    request: Request,
) -> laravel::Result<EventStream> {
    me.authorize(TeamPolicy::resend, ()).await?;
    // The stream sends every header, signatures and all, so the app on the laptop can check them.
    // Only the CLI gets that; other apps read webhooks with credentials hidden.
    if let Via::OauthClient { id, .. } = &me.via
        && OauthGrant::find(*id)
            .await?
            .is_none_or(|grant| grant.client_id != clients::CLI)
    {
        return Err(laravel::abort_with(
            403,
            "This app can't listen for webhooks. Use the Unmissed CLI: unmissed listen.",
        ));
    }

    let source_id = source.id;
    let token_hash = request.bearer_token().map(ApiToken::hash).unwrap_or_default();
    let via = me.via.clone();
    let given = |value: Option<String>| Some(value?.trim().to_owned()).filter(|value| !value.is_empty());
    let now = Snapshot::now().await?;
    let (mut cursor, ready) = match (given(from.cursor), given(from.after)) {
        (Some(cursor), _) => match cursor.parse::<Cursor>() {
            Ok(cursor) if !cursor.is_ahead_of(&now) => {
                let ready = cursor.started_id();
                (cursor, ready)
            }
            _ => invalid!(cursor => INVALID_CURSOR.to_owned()),
        },
        (None, Some(after)) => match after.parse::<WebhookId>() {
            Ok(after) => (Cursor::resume_after(source_id, after, now).await?, after),
            Err(error) => invalid!(after => error.to_string()),
        },
        (None, None) => {
            let cursor = Cursor::starting_at(now);
            let ready = cursor.started_id();
            (cursor, ready)
        }
    };

    Ok(EventStream::channel(async move |sender| {
        sender.send(Event::new("ready", ready.to_string())).await?;
        let mut check_at = laravel::now().timestamp().plus(CHECK_EVERY.seconds());

        loop {
            let (webhooks, more) = cursor.next(source_id, Snapshot::now().await?).await?;

            for (webhook, next) in webhooks {
                let id = webhook.id.to_string();
                let data = serde_json::to_string(&StreamedWebhook::new(webhook, next))?;
                sender.send(Event::new("webhook", data).id(id)).await?;
            }

            // A revoked token or app, or one whose owner is now a viewer, stops getting webhooks even while
            // a backlog is sending, and a ping notices a client that left, so a quiet source isn't
            // polled for nobody...
            let now = laravel::now().timestamp();
            if now >= check_at {
                if !still_listening(&via, &token_hash).await? {
                    return Ok(());
                }
                sender.send(Event::new("ping", "")).await?;
                check_at = now.plus(CHECK_EVERY.seconds());
            }

            if !more {
                task::sleep(1.seconds()).await;
            }
        }
    })
    .without_end_event())
}

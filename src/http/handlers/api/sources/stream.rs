use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::db;
use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use laravel::str::Uuid;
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
/// How long a skipped range is watched for a webhook whose insert commits late.
const LATE_SECONDS: i64 = 30;
const MAX_GAPS: usize = 500;

#[laravel::query]
pub struct StreamFrom {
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
}

impl From<Webhook> for StreamedWebhook {
    fn from(webhook: Webhook) -> Self {
        Self {
            id: webhook.id,
            headers: webhook.header_pairs(),
            body: STANDARD.encode(&webhook.body),
            method: webhook.method,
            rejection: webhook.rejection,
            duplicate_of: webhook.duplicate_of,
            created_at: webhook.created_at,
        }
    }
}

/// Webhooks received after `after`, oldest first, at most `limit`...
pub async fn received_after(source_id: SourceId, after: WebhookId, limit: u64) -> laravel::Result<Vec<Webhook>> {
    Webhook::query()
        .filter(Webhook::source_id.eq(source_id))
        .filter(Webhook::id.gt(after))
        .order_by(Webhook::id)
        .limit(limit)
        .get()
        .await
}

/// Where a stream is in a source's webhooks.
///
/// IDs are made when an insert starts, not when it commits, so a webhook can show up after one
/// with a higher ID. The range between each webhook sent and the one before is watched for a
/// while, and a webhook that lands in one is still sent. A stream picking up where another left off first sends the source's last
/// few seconds of webhooks again, since the old stream's gaps were lost, and the CLI skips the
/// ones it already has.
pub struct Cursor {
    pub after: WebhookId,
    /// Sorted by `above`, and never overlapping.
    gaps: Vec<Gap>,
    /// While resuming, the ID the replay of recent webhooks has reached.
    replayed: Option<WebhookId>,
    replay_since: Timestamp,
}

/// IDs between `above` and `below`, not seen yet, that a late commit could still fill.
struct Gap {
    above: WebhookId,
    below: WebhookId,
    until: Timestamp,
    polls_left: u32,
}

impl Gap {
    /// Watched for at least `LATE_SECONDS` and as many polls, so a stream held up sending a big
    /// webhook doesn't stop watching before it's looked again.
    fn new(above: WebhookId, below: WebhookId, now: Timestamp) -> Self {
        Self {
            above,
            below,
            until: now.plus(LATE_SECONDS.seconds()),
            polls_left: LATE_SECONDS as u32,
        }
    }
}

impl Cursor {
    pub fn new(after: WebhookId) -> Self {
        Self {
            after,
            gaps: Vec::new(),
            replayed: None,
            replay_since: laravel::now().timestamp(),
        }
    }

    pub fn resume(after: WebhookId) -> Self {
        Self {
            replayed: Some(WebhookId::from_uuid(Uuid::nil())),
            replay_since: laravel::now().timestamp().minus(LATE_SECONDS.seconds()),
            ..Self::new(after)
        }
    }

    /// The next webhooks to send, at most `BATCH`: recent ones again when resuming, then any
    /// that committed late, then new ones in order. The second value says whether more are
    /// ready.
    pub async fn next(&mut self, source_id: SourceId) -> laravel::Result<(Vec<Webhook>, bool)> {
        if let Some(replayed) = self.replayed {
            let webhooks = Webhook::query()
                .filter(Webhook::source_id.eq(source_id))
                .filter(Webhook::id.gt(replayed))
                .filter(Webhook::id.le(self.after))
                .filter(Webhook::created_at.gt(self.replay_since))
                .order_by(Webhook::id)
                .limit(BATCH)
                .get()
                .await?;
            let more = webhooks.len() as u64 == BATCH;
            self.replayed = webhooks.last().map(|webhook| webhook.id).filter(|_| more);

            return Ok((webhooks, true));
        }

        let now = laravel::now().timestamp();
        for gap in &mut self.gaps {
            gap.polls_left = gap.polls_left.saturating_sub(1);
        }
        self.gaps.retain(|gap| gap.until > now || gap.polls_left > 0);

        let mut webhooks = self.late(source_id).await?;
        let room = BATCH - webhooks.len() as u64;
        if room == 0 {
            return Ok((webhooks, true));
        }

        let new = received_after(source_id, self.after, room).await?;
        let more = new.len() as u64 == room;

        for webhook in &new {
            self.gaps.push(Gap::new(self.after, webhook.id, now));
            self.after = webhook.id;
        }
        // A busy source opens a gap with every webhook; the oldest are the least likely to still fill.
        if self.gaps.len() > MAX_GAPS {
            self.gaps.drain(..self.gaps.len() - MAX_GAPS);
        }
        webhooks.extend(new);

        Ok((webhooks, more))
    }

    /// Up to `BATCH` webhooks that landed in a gap, looked up range by range on the index.
    async fn late(&mut self, source_id: SourceId) -> laravel::Result<Vec<Webhook>> {
        if self.gaps.is_empty() {
            return Ok(Vec::new());
        }

        let join = |ids: Vec<WebhookId>| ids.iter().map(|id| id.uuid().to_string()).collect::<Vec<_>>().join(",");
        let aboves = join(self.gaps.iter().map(|gap| gap.above).collect());
        let belows = join(self.gaps.iter().map(|gap| gap.below).collect());
        let ids: Vec<WebhookId> = db::query!(
            "SELECT w.id FROM unnest(string_to_array({aboves}, ',')::uuid[], string_to_array({belows}, ',')::uuid[])
                 AS gap(above, below)
             JOIN webhooks w ON w.source_id = {source_id} AND w.id > gap.above AND w.id < gap.below
             ORDER BY w.id
             LIMIT {BATCH}"
        )
        .select_as::<WebhookId>()
        .await?;
        if ids.is_empty() {
            return Ok(Vec::new());
        }

        for id in &ids {
            let index = self.gaps.partition_point(|gap| gap.above < *id) - 1;
            let gap = &mut self.gaps[index];
            let upper = Gap {
                above: *id,
                below: gap.below,
                until: gap.until,
                polls_left: gap.polls_left,
            };
            gap.below = *id;
            self.gaps.insert(index + 1, upper);
        }
        self.gaps.retain(|gap| gap.below > gap.above);

        Webhook::query()
            .filter(Webhook::id.is_in(ids))
            .order_by(Webhook::id)
            .get()
            .await
    }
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
    let mut cursor = match from.after.as_deref().map(str::trim).filter(|after| !after.is_empty()) {
        Some(after) => match after.parse::<WebhookId>() {
            Ok(after) => Cursor::resume(after),
            Err(error) => invalid!(after => error.to_string()),
        },
        None => Cursor::new(
            db::query!("SELECT id FROM webhooks WHERE source_id = {source_id} ORDER BY id DESC LIMIT 1")
                .scalar::<WebhookId>()
                .await?
                .unwrap_or(WebhookId::from_uuid(Uuid::nil())),
        ),
    };

    Ok(EventStream::channel(async move |sender| {
        sender.send(Event::new("ready", cursor.after.to_string())).await?;
        let mut check_at = laravel::now().timestamp().plus(CHECK_EVERY.seconds());

        loop {
            let (webhooks, more) = cursor.next(source_id).await?;

            for webhook in webhooks {
                let id = webhook.id.to_string();
                let data = serde_json::to_string(&StreamedWebhook::from(webhook))?;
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

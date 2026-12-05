use std::time::{Duration, Instant};

use laravel::console::{Console, command};
use laravel::prelude::*;
use laravel::task;

use crate::actions::{audit, deliveries, oauth, retention};

const PRUNE_EVERY: Duration = Duration::from_secs(3600);
// A long backlog is worked through between rounds of sending, never in one go...
const PRUNE_BATCHES: usize = 10;
const PRUNE_BACKLOG_EVERY: Duration = Duration::from_secs(60);

/// Forward received webhooks to their destinations until stopped.
#[command("deliveries:work", with_ticks)]
pub async fn work_deliveries(
    /// How many webhooks to send at the same time.
    #[arg(long, default_value_t = 10)]
    concurrency: usize,
    /// Send what is due once, then exit.
    #[arg(long)]
    once: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let shutdown = console.trap_shutdown()?;
    // Claim only what can be sent right away, so no lease runs down while waiting for a free slot...
    let batch = concurrency as i64;

    console.info("Forwarding webhooks...");

    let mut next_prune = Instant::now();

    loop {
        if Instant::now() >= next_prune {
            next_prune = Instant::now() + prune(console).await;
        }

        let sent = deliveries::work(batch, concurrency).await?;

        if once {
            return Ok(0);
        }

        if shutdown.is_requested() {
            console.info("Stopped.");
            return Ok(0);
        }

        if sent == 0 {
            task::select! {
                _ = task::sleep(1.seconds()) => {},
                _ = shutdown.wait() => {},
            }
        }
    }
}

/// Returns when to prune next. A failed cleanup shouldn't stop webhooks being sent, so it's
/// logged and tried again later...
async fn prune(console: &mut Console) -> Duration {
    if let Err(error) = oauth::prune().await {
        tracing::warn!(%error, "Couldn't delete expired OAuth grants and tokens");
    }
    let audit_backlog = match audit::prune(PRUNE_BATCHES).await {
        Ok(pruned) => pruned.more,
        Err(error) => {
            tracing::warn!(%error, "Couldn't delete old audit log entries");
            false
        }
    };

    match retention::prune(PRUNE_BATCHES).await {
        Ok(pruned) => {
            match pruned.deleted {
                0 => {}
                1 => console.info("Deleted 1 webhook past its source's retention."),
                count => console.info(format!("Deleted {count} webhooks past their source's retention.")),
            }

            if pruned.more || audit_backlog {
                PRUNE_BACKLOG_EVERY
            } else {
                PRUNE_EVERY
            }
        }
        Err(error) => {
            tracing::warn!(%error, "Couldn't delete old webhooks");
            PRUNE_EVERY
        }
    }
}

use std::time::{Duration, Instant};

use laravel::console::{Console, command};
use laravel::prelude::*;
use laravel::task;

use crate::actions::{deliveries, retention};

const PRUNE_EVERY: Duration = Duration::from_secs(3600);

/// Forward received webhooks to their destinations until stopped.
#[command("deliveries:work", long_running)]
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
            next_prune = Instant::now() + PRUNE_EVERY;
            prune(console).await;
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

/// A failed cleanup shouldn't stop webhooks being sent, so it's logged and tried again next hour...
async fn prune(console: &mut Console) {
    match retention::prune().await {
        Ok(0) => {}
        Ok(1) => console.info("Deleted 1 webhook past its source's retention."),
        Ok(count) => console.info(format!("Deleted {count} webhooks past their source's retention.")),
        Err(error) => tracing::warn!(%error, "Couldn't delete old webhooks"),
    }
}

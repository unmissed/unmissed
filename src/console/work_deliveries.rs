use laravel::console::{Console, command};
use laravel::prelude::*;
use laravel::task;

use crate::actions::deliveries;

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

    loop {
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

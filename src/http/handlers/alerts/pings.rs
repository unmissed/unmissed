use laravel::inertia;
use laravel::prelude::*;

use crate::actions::alerts::{self, AlertMessage};
use crate::http::handlers::alerts::index;
use crate::models::Alert;

pub async fn store(alert: Alert) -> laravel::Result<Redirect> {
    let message = AlertMessage {
        event: "test",
        subject: "Unmissed alerts work".to_owned(),
        body: "This is a test. You'll get a message like this when one of your apps stops accepting webhooks, and another when it's back.".to_owned(),
        url: None,
    };

    match alerts::send_to(&alert, &message).await {
        Ok(()) => inertia::flash("toast", "Test sent.")?,
        Err(error) => inertia::flash("toast", format!("The test didn't go through: {error}"))?,
    }

    Ok(redirect!(index))
}

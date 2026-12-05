use laravel::prelude::*;
use serde::Serialize;

use crate::actions::actor::{Actor, Via};
use crate::models::Role;

/// Who a token acts for, and how much it may do. `unmissed whoami` shows it.
#[derive(Serialize)]
pub struct Me {
    pub name: String,
    pub email: String,
    /// The person's own role, even when the token is read-only.
    pub role: Role,
    pub access: Access,
    pub via: Via,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Everything the person's role allows.
    Full,
    /// What a viewer can do, whatever the person's role.
    ReadOnly,
}

pub async fn show(me: Actor) -> Json<Me> {
    let (role, access) = match &me.read_only {
        Some(read_only) => (read_only.role, Access::ReadOnly),
        None => (me.role(), Access::Full),
    };

    Json(Me {
        name: me.user.name.clone(),
        email: me.user.email.clone(),
        role,
        access,
        via: me.via.clone(),
    })
}

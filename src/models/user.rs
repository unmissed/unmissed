use laravel::auth::{Access, Authenticatable, RememberToken, policy};
use laravel::db;
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Id, Prefixed};

/// Admins change what Unmissed does with webhooks and who's on the team. Members see every webhook
/// and can send them again. Viewers only look.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Admin,
    Member,
    Viewer,
}

impl Role {
    /// How a toast names someone with this role, as in "sam@example.com is now a viewer."
    pub fn with_article(self) -> &'static str {
        match self {
            Self::Admin => "an admin",
            Self::Member => "a member",
            Self::Viewer => "a viewer",
        }
    }
}

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: UserId,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[default]
    pub role: Role,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl User {
    /// Takes turns with every other change to who's on the team, until the transaction ends. Two
    /// teammates removing each other at once would otherwise leave nobody, and reopen `/setup`.
    pub async fn lock_team() -> laravel::Result<()> {
        db::query!("SELECT pg_advisory_xact_lock(hashtext('unmissed.team'))")
            .statement()
            .await?;

        Ok(())
    }

    /// Call under `lock_team`: whether this person is still on the team, and still an admin. Their
    /// own request may have been checked before a teammate removed or demoted them.
    pub async fn still_admin(id: UserId) -> laravel::Result<bool> {
        User::query()
            .filter(User::id.eq(id))
            .filter(User::role.eq(Role::Admin))
            .exists()
            .await
    }

    /// Call under `lock_team`: whether anyone but this person is an admin.
    pub async fn other_admins(id: UserId) -> laravel::Result<bool> {
        User::query()
            .filter(User::id.ne(id))
            .filter(User::role.eq(Role::Admin))
            .exists()
            .await
    }
}

pub type UserId = Id<User>;

impl Prefixed for User {
    const PREFIX: &'static str = "user";
    const NOUN: &'static str = "a user";
}

pub struct TeamPolicy;

impl TeamPolicy {
    /// What a member sees when they try something only admins can do.
    pub const ADMINS_ONLY: &str = "Only admins can do that. Ask an admin on your team.";
    /// What a viewer sees when they try to send webhooks anywhere.
    pub const VIEWERS_ONLY_LOOK: &str = "Viewers can only look. Ask an admin to make you a member.";
}

#[policy]
impl TeamPolicy {
    /// Sources, webhooks and their deliveries. Every role can look.
    pub fn view(_user: &User) -> Access {
        Access::allow()
    }

    /// Sources, destinations, alerts and the team itself.
    pub fn manage(user: &User) -> Access {
        if user.role == Role::Admin {
            Access::allow()
        } else {
            Access::deny(Self::ADMINS_ONLY)
        }
    }

    /// Resending webhooks, and the CLI, which sends them on to an app on someone's laptop.
    pub fn resend(user: &User) -> Access {
        if user.role == Role::Viewer {
            Access::deny(Self::VIEWERS_ONLY_LOOK)
        } else {
            Access::allow()
        }
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: laravel::now(),
            password: "password",
            role: Role::Admin,
        })
    }

    pub fn member(self) -> Self {
        self.state(|user, _| user.role(Role::Member))
    }

    pub fn viewer(self) -> Self {
        self.state(|user, _| user.role(Role::Viewer))
    }

    pub fn unverified(self) -> Self {
        self.state(|user, _| user.email_verified_at(None::<Timestamp>))
    }
}

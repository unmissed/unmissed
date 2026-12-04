use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};
use laravel::db::sqlx::AssertSqlSafe;

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);
    let mut postgres = ConnectionConfig::new("postgres://postgres@127.0.0.1/laravel");

    if let Some(schema) = env.get::<String>("DB_SCHEMA").filter(|schema| !schema.is_empty()) {
        postgres = in_schema(postgres, &schema);
    }

    database.add_connection("postgres", postgres).apply_env(env);

    database
}

/// Keeps every table in one Postgres schema, so several copies of the app can share a database.
/// Only that schema is searched: falling back to `public` would let a fresh schema read another
/// copy's tables, including its migrations.
fn in_schema(connection: ConnectionConfig, schema: &str) -> ConnectionConfig {
    assert!(
        is_identifier(schema),
        "DB_SCHEMA must be lowercase letters, digits and underscores, starting with a letter or underscore. Got {schema:?}."
    );

    // Checking first means a database user without CREATE rights can still use a schema that exists.
    connection
        .initialize(AssertSqlSafe(format!(
            "DO $$ BEGIN IF NOT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = '{schema}') THEN CREATE SCHEMA {schema}; END IF; END $$"
        )))
        .initialize(AssertSqlSafe(format!("SET search_path TO {schema}")))
}

fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();

    name.len() <= 63
        && chars.next().is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

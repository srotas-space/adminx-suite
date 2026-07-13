// adminx-demo/src/main.rs
//
// A complete, runnable adminx app: Axum web framework + SeaORM/SQLite storage
// (zero external DB to install), cookie auth, and one resource (Posts) with a
// custom action. Everything is created and seeded on first run, so a fresh EC2
// box only needs: `JWT_SECRET=... cargo run -p adminx-demo`.

use adminx::prelude::*;
use adminx::storage::{storage, QueryOptions};
use axum::response::Redirect;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Map};
use std::env;

mod resources;
use resources::PostResource;

const SCHEMA_USERS: &str = "CREATE TABLE IF NOT EXISTS adminx_users (\
    id INTEGER PRIMARY KEY AUTOINCREMENT, \
    email TEXT NOT NULL UNIQUE, \
    encrypted_password TEXT NOT NULL, \
    role TEXT NOT NULL DEFAULT 'admin', \
    mfa_enabled BOOLEAN NOT NULL DEFAULT 0, \
    mfa_secret TEXT, \
    mfa_backup_codes TEXT)";

const SCHEMA_POSTS: &str = "CREATE TABLE IF NOT EXISTS posts (\
    id INTEGER PRIMARY KEY AUTOINCREMENT, \
    title TEXT NOT NULL, \
    body TEXT, \
    published BOOLEAN NOT NULL DEFAULT 0)";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,sqlx=warn".into()),
        )
        .init();

    // --- configuration (all overridable via env) ---
    let database_url =
        env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://adminx_demo.db?mode=rwc".to_string());
    let jwt_secret = env::var("JWT_SECRET").unwrap_or_else(|_| {
        tracing::warn!("JWT_SECRET not set — using an insecure demo secret. Set one in production.");
        "demo-insecure-jwt-secret-change-me-please-000".to_string()
    });
    let port: u16 = env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);
    let admin_email = env::var("ADMINX_EMAIL").unwrap_or_else(|_| "admin@demo.io".to_string());
    let admin_password = env::var("ADMINX_PASSWORD").unwrap_or_else(|_| "adminpassword".to_string());
    // Behind plain HTTP (default EC2 demo) the Secure cookie flag must be off, or
    // the browser drops the auth cookie. Set ADMINX_SECURE_COOKIE=1 behind HTTPS.
    let secure_cookie = env::var("ADMINX_SECURE_COOKIE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    // --- storage + schema ---
    let store = adminx::seaorm::connect(&database_url).await?;
    store.execute_sql(SCHEMA_USERS).await?;
    store.execute_sql(SCHEMA_POSTS).await?;
    set_storage(Box::new(store));

    // --- auth ---
    configure_auth(AuthConfig {
        jwt_secret,
        token_ttl_secs: 86_400,
        admin_table: "adminx_users".to_string(),
        secure_cookie,
    });

    // --- seed admin + sample posts (idempotent) ---
    seed_admin(&admin_email, &admin_password).await?;
    seed_posts().await;

    // --- resources ---
    register_resource(Box::new(PostResource));

    // --- serve ---
    let app = Router::new()
        .route("/", get(|| async { Redirect::to("/adminx") }))
        .nest("/adminx", adminx::axum::router());

    let addr = format!("0.0.0.0:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("▶ adminx demo listening on http://{addr}/adminx");
    tracing::info!("  login: {admin_email} / {admin_password}");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn seed_admin(email: &str, password: &str) -> Result<(), Box<dyn std::error::Error>> {
    let exists = matches!(
        storage().find_one_by("adminx_users", "email", email).await,
        Ok(Some(_))
    );
    if !exists {
        create_admin(email, password, "admin").await?;
        tracing::info!("seeded admin user: {email}");
    }
    Ok(())
}

async fn seed_posts() {
    let opts = QueryOptions {
        page: 1,
        per_page: 1,
        sort_by: None,
        sort_desc: false,
        filters: Vec::new(),
    };
    let empty = matches!(storage().list("posts", &opts).await, Ok(p) if p.total == 0);
    if !empty {
        return;
    }

    let samples = [
        ("Welcome to adminx", "One resource definition, any web framework, any database.", true),
        ("Draft: roadmap", "File uploads and field-level permissions are next.", false),
    ];
    for (title, body, published) in samples {
        let mut row = Map::new();
        row.insert("title".to_string(), json!(title));
        row.insert("body".to_string(), json!(body));
        row.insert("published".to_string(), json!(published));
        let _ = storage().create("posts", row).await;
    }
    tracing::info!("seeded {} sample posts", samples.len());
}

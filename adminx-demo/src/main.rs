// adminx-demo/src/main.rs
//
// A complete, runnable adminx app: Axum web framework + SeaORM/SQLite storage
// (zero external DB to install), cookie auth, and one resource (Posts) with a
// custom action. Everything is created and seeded on first run, so a fresh EC2
// box only needs: `JWT_SECRET=... cargo run -p adminx-demo`.

use adminx::prelude::*;
use adminx::rbac::Ability;
use adminx::core::storage::{storage, QueryOptions};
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
    // RBAC tables (adminx_roles, adminx_permissions). `migrate_sql()` is
    // SQLite-flavoured, matching this demo's backend.
    for stmt in adminx::rbac::migrate_sql() {
        store.execute_sql(stmt).await?;
    }
    // Audit table (adminx_audit_versions) + its indexes.
    for stmt in adminx::audit::migrate_sql() {
        store.execute_sql(stmt).await?;
    }
    // Attachment metadata table (adminx_attachments) + its index.
    for stmt in adminx::attachments::migrate_sql() {
        store.execute_sql(stmt).await?;
    }
    set_storage(Box::new(store));

    // --- audit: record every create/update/delete with the acting admin and a
    // per-column before/after diff. Registered before auth so the very first
    // mutation is captured. Best-effort by default: if the log can't be written
    // the change still lands and the failure is logged. ---
    adminx::audit::init(adminx::audit::AuditConfig::default());

    // --- attachments: store uploaded files on local disk under ./adminx_uploads.
    // Posts declare a "cover" image field; the widget appears on each post's
    // detail page. Swap init_local for an object-store backend in production. ---
    adminx::attachments::init_local(
        std::env::var("ADMINX_UPLOAD_DIR").unwrap_or_else(|_| "adminx_uploads".to_string()),
    );

    // --- auth ---
    configure_auth(AuthConfig {
        jwt_secret,
        token_ttl_secs: 86_400,
        admin_table: "adminx_users".to_string(),
        secure_cookie,
    });

    // --- seed users + sample posts (idempotent) ---
    // Three tiers, so the RBAC policy below is visible when you log in as each.
    seed_user(&admin_email, &admin_password, "admin").await?;
    seed_user("editor@demo.io", "editorpassword", "editor").await?;
    seed_user("viewer@demo.io", "viewerpassword", "viewer").await?;
    seed_posts().await;

    // --- RBAC: seed the default policy (only if empty), load it, and register
    // the authorizer. From now on every route is gated per (role, action,
    // resource); edit the grants live under Roles / Permissions in the panel. ---
    adminx::rbac::init(vec![
        // Full access, including the Roles/Permissions editors.
        Ability::role("admin").can_manage_all(),
        // Work with posts (incl. the "publish" custom action) but never delete.
        Ability::role("editor")
            .can("list", "posts")
            .can("read", "posts")
            .can("create", "posts")
            .can("update", "posts")
            .can("publish", "posts"),
        // Read-only across every resource.
        Ability::role("viewer").can_read_all(),
    ])
    .await?;

    // --- resources ---
    register_resource(Box::new(PostResource));
    // Roles + Permissions editors (admin-only), so grants are editable in-panel.
    adminx::rbac::register_resources();
    // The append-only audit log viewer.
    adminx::audit::register_resources();

    // --- serve ---
    let app = Router::new()
        .route("/", get(|| async { Redirect::to("/adminx") }))
        .nest("/adminx", adminx::axum::router());

    let addr = format!("0.0.0.0:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("▶ adminx demo listening on http://{addr}/adminx");
    tracing::info!("  admin  (full access):  {admin_email} / {admin_password}");
    tracing::info!("  editor (no delete):    editor@demo.io / editorpassword");
    tracing::info!("  viewer (read-only):    viewer@demo.io / viewerpassword");
    axum::serve(listener, app).await?;
    Ok(())
}

/// Seed one admin user with the given `role` (idempotent — skips if the email
/// already exists). The `role` string is what the RBAC policy keys off.
async fn seed_user(email: &str, password: &str, role: &str) -> Result<(), Box<dyn std::error::Error>> {
    let exists = matches!(
        storage().find_one_by("adminx_users", "email", email).await,
        Ok(Some(_))
    );
    if !exists {
        create_admin(email, password, role).await?;
        tracing::info!("seeded {role} user: {email}");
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

// adminx-demo/src/main.rs
//
// A complete, runnable adminx app demonstrating every framework/backend combo:
// {Actix | Axum} x {SeaORM/SQLite | MongoDB}, cookie auth, RBAC, audit logging
// and file attachments on a Posts resource. The framework and backend are chosen
// at build time by Cargo feature; everything else is identical across all four.
//
//   cargo run -p adminx-demo                                     # axum + seaorm
//   cargo run -p adminx-demo --no-default-features -F actix,seaorm
//   cargo run -p adminx-demo --no-default-features -F axum,mongo
//   cargo run -p adminx-demo --no-default-features -F actix,mongo

// Exactly one framework and one backend must be selected.
#[cfg(not(any(feature = "axum", feature = "actix")))]
compile_error!("select a web framework: enable feature `axum` or `actix`");
#[cfg(all(feature = "axum", feature = "actix"))]
compile_error!("enable only one web framework: `axum` or `actix`, not both");
#[cfg(not(any(feature = "seaorm", feature = "mongo")))]
compile_error!("select a storage backend: enable feature `seaorm` or `mongo`");
#[cfg(all(feature = "seaorm", feature = "mongo"))]
compile_error!("enable only one storage backend: `seaorm` or `mongo`, not both");

use adminx::core::storage::{storage, QueryOptions};
use adminx::prelude::*;
use adminx::rbac::Ability;
use serde_json::{json, Map};
use std::env;

mod resources;
use resources::PostResource;

#[cfg(feature = "seaorm")]
const SCHEMA_USERS: &str = "CREATE TABLE IF NOT EXISTS adminx_users (\
    id INTEGER PRIMARY KEY AUTOINCREMENT, \
    email TEXT NOT NULL UNIQUE, \
    encrypted_password TEXT NOT NULL, \
    role TEXT NOT NULL DEFAULT 'admin', \
    mfa_enabled BOOLEAN NOT NULL DEFAULT 0, \
    mfa_secret TEXT, \
    mfa_backup_codes TEXT)";

#[cfg(feature = "seaorm")]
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
    #[cfg(feature = "seaorm")]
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
    // SeaORM (SQL) needs DDL up front; Mongo creates collections on first write,
    // so the same app just skips the migrations. This is the only backend-shaped
    // branch in the whole program.
    #[cfg(feature = "seaorm")]
    {
        let store = adminx::seaorm::connect(&database_url).await?;
        store.execute_sql(SCHEMA_USERS).await?;
        store.execute_sql(SCHEMA_POSTS).await?;
        // SQLite-flavoured DDL for the optional-feature tables.
        for stmt in adminx::rbac::migrate_sql() {
            store.execute_sql(stmt).await?;
        }
        for stmt in adminx::audit::migrate_sql() {
            store.execute_sql(stmt).await?;
        }
        for stmt in adminx::attachments::migrate_sql() {
            store.execute_sql(stmt).await?;
        }
        set_storage(Box::new(store));
    }
    #[cfg(feature = "mongo")]
    {
        // e.g. mongodb://127.0.0.1:27017 ; collections auto-create.
        let mongo_uri =
            env::var("MONGODB_URI").unwrap_or_else(|_| "mongodb://127.0.0.1:27017".to_string());
        let db_name = env::var("MONGODB_DB").unwrap_or_else(|_| "adminx_demo".to_string());
        adminx::mongo::init(&mongo_uri, &db_name).await?;
        tracing::info!("connected to MongoDB {mongo_uri} / {db_name}");
    }

    // --- audit: record every create/update/delete with the acting admin and a
    // per-column before/after diff. Registered before auth so the very first
    // mutation is captured. Best-effort by default: if the log can't be written
    // the change still lands and the failure is logged. ---
    adminx::audit::init(adminx::audit::AuditConfig::default());

    // --- attachments: store uploaded files on local disk under ./adminx_uploads.
    // Posts declare a "cover" image field; the widget appears on each post's
    // detail page.
    //
    // For cloud storage, swap this one line for a backend from `adminx-cloud`
    // (nothing else changes — the routes, widget and lifecycle are identical):
    //     adminx::attachments::init(adminx_cloud::s3_from_env("my-bucket")?);
    //     adminx::attachments::init(adminx_cloud::gcs_from_env("my-bucket")?);
    //     adminx::attachments::init(adminx_cloud::azure_from_env("my-container")?);
    adminx::attachments::init_local(
        std::env::var("ADMINX_UPLOAD_DIR").unwrap_or_else(|_| "adminx_uploads".to_string()),
    );

    // --- search: register the in-memory (BM25) backend. Posts declare
    // search_fields(), so create/update/delete now keep the index in sync and
    // the Posts list page gains a search box. Swap init_memory() for a
    // Meilisearch backend in production (nothing else changes). The in-memory
    // index is non-persistent, so it's backfilled from the DB below. ---
    adminx::search::init_memory();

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

    // --- search backfill: the in-memory index starts empty on each boot, so
    // load the existing posts and index them once. New writes stay in sync
    // automatically from here. (A persistent backend like Meilisearch wouldn't
    // need this on every start.) ---
    {
        let opts = QueryOptions {
            page: 1,
            per_page: 1000,
            sort_by: None,
            sort_desc: false,
            filters: Vec::new(),
        };
        if let Ok(page) = storage().list("posts", &opts).await {
            let _ = adminx::search::reindex(&PostResource, &page.rows).await;
        }
    }

    // --- serve ---
    // The only framework-shaped branch. The resources, auth, RBAC, audit and
    // attachments above are all identical regardless of which one runs.
    let addr = format!("0.0.0.0:{port}");
    tracing::info!("▶ adminx demo listening on http://{addr}/adminx");
    tracing::info!("  admin  (full access):  {admin_email} / {admin_password}");
    tracing::info!("  editor (no delete):    editor@demo.io / editorpassword");
    tracing::info!("  viewer (read-only):    viewer@demo.io / viewerpassword");

    #[cfg(feature = "axum")]
    {
        use axum::response::Redirect;
        use axum::routing::get;
        use axum::Router;
        let app = Router::new()
            .route("/", get(|| async { Redirect::to("/adminx") }))
            .nest("/adminx", adminx::axum::router());
        let listener = tokio::net::TcpListener::bind(&addr).await?;
        axum::serve(listener, app).await?;
    }
    #[cfg(feature = "actix")]
    {
        use actix_web::{web, App, HttpResponse, HttpServer};
        HttpServer::new(|| {
            App::new()
                .route(
                    "/",
                    web::get().to(|| async {
                        HttpResponse::Found()
                            .append_header(("Location", "/adminx"))
                            .finish()
                    }),
                )
                .service(adminx::actix::scope())
        })
        .bind(&addr)?
        .run()
        .await?;
    }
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

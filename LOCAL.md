# Local development & testing

Build, test, and run adminx **locally** from this repo — the zero-setup SQLite
demo, the full test suite, and the two consumer apps that mount adminx alongside
a real Postgres/Mongo application.

> Paths are relative to the repo root: the workspace is `crates/adminx-suite/`,
> the consumer test apps are in `projects/`.

- [Prerequisites](#prerequisites)
- [Build & test the workspace](#build--test-the-workspace)
- [Run the demo (SQLite — zero infra)](#run-the-demo-sqlite--zero-infra)
- [Run the consumer test apps](#run-the-consumer-test-apps)
- [Use the crates in your own project](#use-the-crates-in-your-own-project)
- [Troubleshooting](#troubleshooting)
- [Handy one-liners](#handy-one-liners)

---

## Prerequisites

- **Rust** 1.89+ (`rustup show` — the workspace pins `1.89.0`).
- For the **demo** (`adminx-demo`): nothing else — it uses a local SQLite file.
- For the **consumer test apps** (`actixtest`, `axumtest`): PostgreSQL, MongoDB,
  and Redis running locally (Redis/Mongo are for the `qrush` half of those apps).

Spin the services up with Docker if you don't have them:

```bash
docker run -d --name adminx-pg    -p 5432:5432 \
  -e POSTGRES_USER=qrush -e POSTGRES_PASSWORD=qrush -e POSTGRES_DB=actixtest postgres:16
# create the second DB used by axumtest
docker exec adminx-pg psql -U qrush -d actixtest -c "CREATE DATABASE axumtest;"

docker run -d --name adminx-mongo -p 27017:27017 mongo:7
docker run -d --name adminx-redis -p 6379:6379 redis:7
```

---

## Build & test the workspace

```bash
cd crates/adminx-suite

cargo build --workspace            # build every crate
cargo test  --workspace            # run the whole test suite
```

The tests need **no external services** — they use mock storage or a temp-file
SQLite DB. What they cover:

| Test | Crate | Verifies |
|---|---|---|
| `tests/ui_render.rs` | adminx-core | list/new/view/dashboard render, form redirects, JSON API |
| `tests/auth.rs` | adminx-core | JWT round-trip, RBAC (API 401 / UI 303), login handler |
| `tests/actions_export.rs` | adminx-core | custom action dispatch, CSV/JSON export |
| `export.rs` unit | adminx-core | CSV escaping |
| `tests/sqlite_crud.rs` | adminx-seaorm | real SQLite CRUD + `COUNT(*)` |
| `tests/build.rs` | adminx-axum | the Axum router assembles with no route conflicts |
| `convert.rs` units | adminx-mongo | BSON→JSON (ObjectId→hex), id filter |

---

## Run the demo (SQLite — zero infra)

The fastest way to click around a live adminx UI:

```bash
cd crates/adminx-suite
JWT_SECRET=$(openssl rand -hex 32) cargo run -p adminx-demo
# → http://localhost:8080/adminx     login: admin@demo.io / adminpassword
```

It creates `adminx_demo.db`, seeds an admin + two posts, and serves the panel.
Override anything via env vars (see the root README's env table). To point the
same demo at Postgres instead:

```bash
DATABASE_URL="postgres://qrush:qrush@127.0.0.1:5432/actixtest" \
JWT_SECRET=$(openssl rand -hex 32) cargo run -p adminx-demo
```

### Smoke-test it with curl

```bash
BASE=http://localhost:8080/adminx
curl -s $BASE/health                                   # {"status":"healthy"}
curl -s -o /dev/null -w "%{http_code}\n" $BASE/posts/api   # 401 (auth on) — or 200 if auth off

# log in, keep the cookie, then hit a protected endpoint
curl -s -c /tmp/jar -o /dev/null --data "email=admin@demo.io&password=adminpassword" $BASE/login
curl -s -b /tmp/jar "$BASE/posts/api"                  # JSON list
curl -s -b /tmp/jar "$BASE/posts/list?download=csv"    # CSV export
```

---

## Run the consumer test apps

`projects/actixtest` (Actix) and `projects/axumtest` (Axum) are full apps that
run **qrush + adminx together** over the same PostgreSQL database. They prove the
suite works as an *external* dependency (path deps) and that adminx coexists with
a real app. They require the services from the Prerequisites section.

### actixtest (Actix adapter)

```bash
cd projects/actixtest
JWT_SECRET=$(openssl rand -hex 32) \
DATABASE_URL="postgres://qrush:qrush@127.0.0.1:5432/actixtest" \
REDIS_URL="redis://127.0.0.1:6379" \
MONGO_URL="mongodb://127.0.0.1:27017" MONGO_DB="actixtest" \
PORT=8081 cargo run
```

- adminx panel: <http://127.0.0.1:8081/adminx>  (admin@demo.io / adminpassword)
- qrush dashboard: <http://127.0.0.1:8081/qrush/metrics>

### axumtest (Axum adapter)

```bash
cd projects/axumtest
JWT_SECRET=$(openssl rand -hex 32) \
DATABASE_URL="postgres://qrush:qrush@127.0.0.1:5432/axumtest" \
REDIS_URL="redis://127.0.0.1:6379" \
MONGO_URL="mongodb://127.0.0.1:27017" MONGO_DB="axumtest" \
PORT=8082 cargo run
```

- adminx panel: <http://127.0.0.1:8082/adminx>
- qrush dashboard: <http://127.0.0.1:8082/qrush/metrics>

Both apps register `Products` / `Categories` / `Orders` resources over the
tables the app already seeds, so the adminx UI shows real data immediately.

---

## Use the crates in your own project

Point a path dep at the **`adminx`** facade (adjust the relative path for your
project's location) and select your framework + storage with features — see the
[root README](README.md#installation--pick-your-cargotoml) for the full matrix.
Example (Axum + Mongo):

```toml
[dependencies]
adminx      = { path = "../crates/adminx-suite/adminx", features = ["axum", "mongo"] }
axum        = "0.8"
tokio       = { version = "1", features = ["full"] }
serde_json  = "1"
async-trait = "0.1"
```

If your project is its own workspace, add an empty `[workspace]` table to its
`Cargo.toml` so it isn't absorbed by a parent workspace.

---

## Troubleshooting

| Symptom | Cause / fix |
|---|---|
| `expected Router, found Router` when nesting adminx | Axum version mismatch — `adminx-axum` targets **axum 0.8**; use `axum = "0.8"` in your app. |
| Login succeeds but you're redirected back to login | The `Secure` cookie flag over plain HTTP. Set `secure_cookie: false` (or `ADMINX_SECURE_COOKIE` unset) for local HTTP. |
| Mongo view/edit links use `/view/undefined` | Set `fn primary_key(&self) -> &'static str { "_id" }` on Mongo-backed resources. |
| Everything is publicly accessible | Auth is disabled until you call `configure_auth(..)`. |
| `find_one_by not supported` on login | The storage backend must implement it — SeaORM and Mongo do; a custom backend needs to. |

---

## Handy one-liners

```bash
# format + lint the whole workspace
cargo fmt --all && cargo clippy --workspace --all-targets

# run a single test with output
cargo test -p adminx-core --test auth -- --nocapture

# just the storage CRUD test against SQLite
cargo test -p adminx-seaorm --test sqlite_crud
```

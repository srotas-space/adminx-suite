# adminx-demo

> A complete [`adminx`](https://crates.io/crates/adminx) app you can run in one command and deploy to a single EC2 box.

Built on the single **`adminx`** facade (`features = ["axum", "seaorm", "rbac"]`):

- **Axum** web framework + **SeaORM / SQLite** storage — no external database to install
- Cookie-based **auth** with three seeded users at different permission tiers
- **DB-backed RBAC** (`adminx-rbac`) — per-(role, action, resource) permissions, editable in the panel
- One resource — **Posts** — with a custom form, a `publish` custom action, and CSV/JSON export
- Schema + sample data created automatically on first run

## Run locally

```bash
JWT_SECRET=$(openssl rand -hex 32) cargo run -p adminx-demo
# → http://localhost:8080/adminx   (login: admin@demo.io / adminpassword)
```

That's it — a `adminx_demo.db` SQLite file is created in the working directory,
tables are created, and three users + two sample posts are seeded.

## Trying the RBAC

The demo wires the optional **`adminx-rbac`** crate and seeds a three-tier policy
on first run (into `adminx_roles` / `adminx_permissions`). Log in as each user to
feel the difference:

| Login | Role | Can do |
|---|---|---|
| `admin@demo.io` / `adminpassword` | `admin` | **everything** (incl. the Roles & Permissions editors) |
| `editor@demo.io` / `editorpassword` | `editor` | list / read / create / update posts **and** the `publish` action — but **not delete** |
| `viewer@demo.io` / `viewerpassword` | `viewer` | **read-only** across every resource |

So an editor sees a Delete button that returns a `401`/redirect, while an admin's
succeeds; a viewer can open records but not create or edit. The policy lives in
the DB — open **Permissions** in the panel as admin and add or remove a grant,
and it takes effect immediately (the cache reloads on write). The starting policy
is declared in `src/main.rs`:

```rust
adminx::rbac::init(vec![
    Ability::role("admin").can_manage_all(),
    Ability::role("editor")
        .can("list", "posts").can("read", "posts")
        .can("create", "posts").can("update", "posts")
        .can("publish", "posts"),          // a custom action, by name
    Ability::role("viewer").can_read_all(),
]).await?;
```

Wiring it took three lines beyond a plain app: create the tables
(`adminx::rbac::migrate_sql()`), call `adminx::rbac::init(..)`, and — to edit
grants in the panel — `adminx::rbac::register_resources()`. Drop the `rbac`
feature and those calls, and the app falls back to plain role-gated routes.

### Configuration (environment variables)

| Var | Default | Purpose |
|-----|---------|---------|
| `JWT_SECRET` | *(insecure demo value + warning)* | HS256 signing key — **set this** |
| `DATABASE_URL` | `sqlite://adminx_demo.db?mode=rwc` | any SeaORM URL (`postgres://…`, `mysql://…`, `sqlite://…`) |
| `PORT` | `8080` | listen port |
| `ADMINX_EMAIL` | `admin@demo.io` | seeded admin email |
| `ADMINX_PASSWORD` | `adminpassword` | seeded admin password |
| `ADMINX_SECURE_COOKIE` | `false` | set `1` when served over HTTPS |

To point at Postgres instead of SQLite, just change the URL — the app code is identical:

```bash
DATABASE_URL="postgres://user:pass@localhost/adminx" JWT_SECRET=… cargo run -p adminx-demo
```

## Deploy on an AWS EC2 instance

Minimal path — a single Amazon Linux 2023 / Ubuntu instance serving on port 8080.

### 1. Launch & open the port
- Launch a `t3.small` (2 GB RAM is comfortable for the Rust build; or build elsewhere and copy the binary).
- In the instance's **Security Group**, add an inbound rule: **Custom TCP, port 8080, source your IP** (or `0.0.0.0/0` for a public demo).

### 2. Build

```bash
# on the instance (Ubuntu shown)
sudo apt-get update && sudo apt-get install -y build-essential pkg-config
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source "$HOME/.cargo/env"

git clone <your-repo> && cd <repo>/adminx-suite
cargo build --release -p adminx-demo      # binary → target/release/adminx-demo
```

> Low on RAM? Build on your laptop with the same target and `scp target/release/adminx-demo` to the box — it's a single static-ish binary (needs the system TLS/libc).

### 3. Run as a service (systemd)

```ini
# /etc/systemd/system/adminx-demo.service
[Unit]
Description=adminx demo
After=network.target

[Service]
WorkingDirectory=/opt/adminx
ExecStart=/opt/adminx/adminx-demo
Environment=JWT_SECRET=REPLACE_WITH_openssl_rand_hex_32
Environment=DATABASE_URL=sqlite:///opt/adminx/adminx_demo.db?mode=rwc
Environment=PORT=8080
Restart=always
User=ec2-user

[Install]
WantedBy=multi-user.target
```

```bash
sudo mkdir -p /opt/adminx && sudo cp target/release/adminx-demo /opt/adminx/
sudo systemctl daemon-reload && sudo systemctl enable --now adminx-demo
sudo systemctl status adminx-demo
```

Visit `http://<EC2_PUBLIC_IP>:8080/adminx`.

### 4. (Recommended) TLS via nginx

Serve behind nginx with a Let's Encrypt cert, proxy to `127.0.0.1:8080`, and set
`ADMINX_SECURE_COOKIE=1` so the auth cookie carries the `Secure` flag:

```nginx
server {
    listen 443 ssl;
    server_name admin.example.com;
    # ssl_certificate ... (certbot)
    location / { proxy_pass http://127.0.0.1:8080; proxy_set_header Host $host; }
}
```

Then change the service port to something internal (e.g. `PORT=8080`, only
reachable locally) and add `Environment=ADMINX_SECURE_COOKIE=1`.

## Security notes for a real deployment
- Always set a strong `JWT_SECRET` (`openssl rand -hex 32`).
- Change the seeded admin password (`ADMINX_PASSWORD`) or delete the seed user.
- **Delete the demo `editor@demo.io` / `viewer@demo.io` users** — they exist only
  to show the RBAC tiers and ship with known passwords.
- Serve over HTTPS and set `ADMINX_SECURE_COOKIE=1`.
- Restrict the security group to known IPs for an internal admin panel.

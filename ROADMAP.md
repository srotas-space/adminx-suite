# adminx roadmap

adminx is built in phases. This tracks what's shipped and what's next. Dates are
intentionally omitted — priorities shift with feedback ([open an issue](https://github.com/srotas-space/adminx/issues)
or [discussion](https://github.com/srotas-space/adminx/discussions) to weigh in).

## ✅ Shipped

- **Neutral core** — one `Resource` definition, `ReqCtx`/`ApiResponse`, registry.
- **Frameworks** — Actix Web and Axum adapters (swap with one Cargo feature).
- **Storage** — SeaORM (PostgreSQL / MySQL / SQLite) and MongoDB backends.
- **CRUD** — auto REST/JSON API + rendered HTML admin UI per resource.
- **List filters** — text, select, boolean, and date-range (collapsible sidebar).
- **Auth & RBAC** — JWT-in-cookie login, role-gated routes.
- **MFA** — TOTP (authenticator apps) with one-time backup codes.
- **CSRF protection** — double-submit token on every built-in form (auth + resource).
- **Rate limiting** — per-account throttling on login and MFA attempts.
- **Fine-grained RBAC** — optional `adminx-rbac` crate: DB-backed per-(role, action, resource) permissions, editable in the panel.
- **Audit logging** — optional `adminx-audit` crate: every create/update/delete
  recorded with the acting admin and a per-column before/after diff, over SQL or
  Mongo, browsable from an append-only in-panel log.
- **Custom actions**, **CSV / JSON export**, pagination, sorting, soft-delete.
- **Seeding + admin CLI** — `adminx create-admin` and `adminx seed` (SQL or Mongo).
- **Dark-mode UI** (TailwindCSS + Tera).

## 🛠️ In progress / next

- **Mandatory MFA** — an opt-in switch to require MFA (today setup is a skippable prompt).
- **Backup-code regeneration** from an in-panel account page.
- **Import** to complement export (CSV/JSON in).
- **Relations** — friendly foreign-key display and pickers.
- **Custom pages** — mount arbitrary dashboard pages alongside resources.
- **UI themes** — configurable brand colors / logo.

## 💡 Exploring

- Field-level permissions.
- **Audit: a per-record history tab** — `/{resource}/view/{id}` currently has no
  link to that record's log; it needs a route in both web adapters and a diff
  template. Today you filter the log by `item_type` + `item_id`.
- **Audit: revert** — reinstating a previous version, once the FK and
  readonly-column rules around it are settled.
- **Audit coverage for overriding resources** — the hook sits on the `Resource`
  trait's default CRUD, so a resource that overrides `create`/`update`/`delete`
  records nothing. `adminx-rbac`'s `PermissionResource` overrides all three, so
  permission edits are currently unaudited.
- Pluggable auth providers (OAuth / SSO).
- **Distributed rate limiting** — a shared-store backend so per-account limits hold
  across replicas (today's counters are per-process).
- **Distributed RBAC cache** — a shared-store/TTL invalidation so `adminx-rbac`
  permission edits propagate across replicas (today's cache reloads per-process).
- More storage backends.

Contributions are welcome — see the [issues](https://github.com/srotas-space/adminx/issues).

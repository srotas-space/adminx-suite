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
  Mongo, browsable from an append-only in-panel log and a per-record **History**
  page linked from every detail view.
- **File attachments** — optional `adminx-attachments` crate: attach files to
  any resource (`file_fields()`), metadata over SQL or Mongo, with attach/serve/
  detach routes and an upload widget on the detail page. Replaces on re-upload
  and purges on record delete.
- **Cloud storage backends** — optional `adminx-cloud` crate: AWS S3, Google
  Cloud Storage and Azure Blob for attachment bytes, over one `object_store`-
  backed `BlobStore`, enabled per-provider by feature flag. One-line swap from
  local disk; everything above the backend is unchanged.
- **Framework/backend parity** — audit, attachments and RBAC all verified running
  across every combination of {Actix, Axum} x {SeaORM/SQLite, MongoDB}. Mongo now
  aliases `_id` to `id`, so a resource written for SQL runs unchanged on Mongo.
  `scripts/matrix.sh` boots the demo in all four combos and smoke-tests the full
  upload/serve/audit/purge lifecycle over HTTP.
- **Full-text search** — optional `adminx-search` crate, powered by the
  standalone `searchex` crate: resources declare `search_fields()`, writes keep
  the index in sync automatically, and the list page gains a `?q=` search box
  with BM25 relevance. In-memory backend by default; Meilisearch via a feature.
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
- **Attachments: image variants** — lazy thumbnails/resizes and signed public
  URLs (today files are served auth-gated, full-size).
- **Audit: revert** — reinstating a previous version, once the FK and
  readonly-column rules around it are settled.
- Pluggable auth providers (OAuth / SSO).
- **Distributed rate limiting** — a shared-store backend so per-account limits hold
  across replicas (today's counters are per-process).
- **Distributed RBAC cache** — a shared-store/TTL invalidation so `adminx-rbac`
  permission edits propagate across replicas (today's cache reloads per-process).
- More storage backends.

Contributions are welcome — see the [issues](https://github.com/srotas-space/adminx/issues).

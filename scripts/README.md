# adminx verification scripts

End-to-end checks that the full feature stack runs identically across every
web-framework / storage-backend combination.

## `matrix.sh` — the full 2×2

Builds and boots the demo in each of the four combos and runs the smoke test
against it:

|          | SeaORM / SQLite | MongoDB |
| -------- | --------------- | ------- |
| **Axum**  | ✓ | ✓ |
| **Actix** | ✓ | ✓ |

```bash
# from the adminx-suite workspace root
./scripts/matrix.sh
```

- The **SeaORM** combos need nothing — SQLite is embedded.
- The **Mongo** combos need a MongoDB reachable at `$MONGODB_URI`
  (default `mongodb://127.0.0.1:27017`). If none is reachable they are **skipped**
  with a notice, so the script is safe to run without Mongo.

Exit status is non-zero if any combo fails, so it drops straight into CI. To run
the whole matrix in CI, start a MongoDB service and export `MONGODB_URI`.

## `smoke.sh` — one running instance

The per-instance test `matrix.sh` calls. Point it at an already-running demo:

```bash
bash scripts/smoke.sh http://127.0.0.1:8080/adminx /tmp/jar.txt
```

It drives the whole lifecycle over HTTP — login → create → **multipart file
upload** → **byte-identical serve** → **audit recorded** → detach → delete →
**purge verified** — so it exercises auth, CSRF, RBAC, audit and attachments
together. The post id is scraped from the page, so it works for both SQLite
integer ids and Mongo ObjectIds.

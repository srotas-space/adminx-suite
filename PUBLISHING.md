# Publishing adminx to crates.io

> Release checklist for the `adminx` v2.0.0 family. Publishing is **irreversible**
> — read [Notes](#notes) before running `cargo publish`.

The `adminx` facade depends on the other crates, so they must be published **in
dependency order**. A crate can only be published once its dependencies already
exist on crates.io.

```
1. adminx-core
2. adminx-seaorm   adminx-mongo   adminx-actix   adminx-axum   (each depends only on core)
3. adminx          (facade — depends on all of the above)
```

`adminx-demo` is `publish = false` and is never published.

---

## 0. One-time setup

```bash
# Log in with a crates.io API token (https://crates.io/settings/tokens)
cargo login <YOUR_TOKEN>
```

**Check the crate names are available (or already yours).** You own `adminx`
(v1.0.0 is published), but the `adminx-*` names must be free or owned by you:

```bash
for c in adminx-core adminx-seaorm adminx-mongo adminx-actix adminx-axum; do
  echo -n "$c: "; cargo search "$c" | head -1
done
```

If a name is taken by someone else, rename that crate (and update the `path`/name
references) before publishing.

---

## 1. Versions

| Crate | Version | Note |
|---|---|---|
| `adminx-core`, `-seaorm`, `-mongo`, `-actix`, `-axum` | `0.1.0` | first release |
| `adminx` (facade) | `2.0.0` | **major bump** over the old monolithic v1.0.0 — not API-compatible |

The facade's dependency entries already carry both a `path` (for local builds)
and a `version` (used on crates.io), e.g.
`adminx-core = { path = "../adminx-core", version = "0.1.0" }`. Cargo uses the
`version` when publishing. No edits needed unless you bump a version.

---

## 2. Dry-run each crate

From `crates/adminx-suite/`. Dry-run packages and compiles the crate exactly as
crates.io would, without uploading:

```bash
cargo publish -p adminx-core --dry-run
# (the -seaorm/-mongo/-actix/-axum dry-runs need adminx-core already published;
#  see the note below)
```

> Because the adapters and the facade depend on `adminx-core` **by version**, a
> dry-run of them fails until `adminx-core` is actually on crates.io. So verify
> `adminx-core` with `--dry-run`, publish it for real, then proceed down the list.

---

## 3. Publish in order

```bash
cd crates/adminx-suite

# 1) core
cargo publish -p adminx-core

# 2) storage + framework adapters (after core is live on the index)
cargo publish -p adminx-seaorm
cargo publish -p adminx-mongo
cargo publish -p adminx-actix
cargo publish -p adminx-axum

# 3) the facade (after all of the above are live)
cargo publish -p adminx
```

`cargo publish` waits for the crate to appear in the index before returning, so
the next command in the list resolves. If you hit a transient "dependency not
found yet" error, wait ~30–60s for index propagation and retry that one crate.

---

## 4. Verify

```bash
# In a scratch directory, confirm the published facade resolves:
cargo new /tmp/adminx-check && cd /tmp/adminx-check
cargo add adminx --features axum,seaorm
cargo add tokio --features full
cargo add axum@0.8 serde_json async-trait
cargo build
```

Then check the docs built on <https://docs.rs/adminx> (docs.rs uses the
`features = ["axum", "seaorm"]` set from the facade's `[package.metadata.docs.rs]`).

---

## Notes

- **Irreversible.** A published `name@version` can never be overwritten or truly
  deleted (only *yanked*, which hides it from new resolutions). Double-check
  versions before each `cargo publish`.
- **Yanking.** To retract a bad release: `cargo yank --version 2.0.0 adminx`
  (and `--undo` to reverse). Yank does not free the version number.
- **The old `adminx` v1.0.0** remains on crates.io after you publish 2.0.0 —
  publishing a new version never removes old ones. Users on `1` stay on the
  monolithic crate until they opt into `2`.
- **LICENSE files (optional).** Every crate declares `license = "MIT"`, which is
  sufficient for crates.io. Add a `LICENSE` file per crate if you want it bundled
  in the package tarball.

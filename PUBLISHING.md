# Publishing adminx to crates.io

> Release checklist for the adminx suite — **11 published crates, one version
> number**. Publishing is **irreversible**; read [Notes](#notes) before running
> `cargo publish`.

Every crate is `version.workspace = true`, so the suite versions in lockstep:
one edit bumps all 11. `adminx-demo` is `publish = false` and is never
published.

The crates depend on each other, and crates.io will only accept a crate whose
dependencies already exist there at the required version. So the order below is
not a suggestion — a crate published out of order fails to resolve.

```
1. adminx-core          (depends on nothing in the suite)
2. adminx-rbac  adminx-audit  adminx-attachments
   adminx-search  adminx-seaorm  adminx-mongo        (each depends on core)
3. adminx-cloud                                       (needs adminx-attachments)
4. adminx-actix  adminx-axum                          (need adminx-seaorm)
5. adminx                                             (facade — needs all of them)
```

Within a numbered step, order does not matter.

---

## 0. One-time setup

```bash
# Log in with a crates.io API token (https://crates.io/settings/tokens)
cargo login <YOUR_TOKEN>
```

---

## 1. Bump the version — **two places**

Both edits are in the workspace `Cargo.toml`. Missing the second is the most
common way a release fails halfway through.

```toml
[workspace.package]
version = "3.1.3"          # ← every crate inherits this

[workspace.dependencies]
adminx-core        = { path = "adminx-core",        version = "3.1.3" }   # ← and
adminx-rbac        = { path = "adminx-rbac",        version = "3.1.3" }   #    all
adminx-audit       = { path = "adminx-audit",       version = "3.1.3" }   #    ten
adminx-attachments = { path = "adminx-attachments", version = "3.1.3" }   #    of
adminx-cloud       = { path = "adminx-cloud",       version = "3.1.3" }   #    these
adminx-search      = { path = "adminx-search",      version = "3.1.3" }
adminx-seaorm      = { path = "adminx-seaorm",      version = "3.1.3" }
adminx-mongo       = { path = "adminx-mongo",       version = "3.1.3" }
adminx-axum        = { path = "adminx-axum",        version = "3.1.3" }
adminx-actix       = { path = "adminx-actix",       version = "3.1.3" }
```

Cargo uses `path` for local builds and `version` when publishing. A patch or
minor bump *appears* to work with stale pins — `"3.1.0"` means `^3.1.0`, which
still admits `3.1.3` — but a **major** bump will not: `^3.1.0` rejects `4.0.0`,
and every crate after `adminx-core` then fails to package. Update all ten
regardless, so the manifests say what they mean.

**Choosing the number.** Lockstep versioning means a breaking change *anywhere*
sets the number for *everything*. Under semver that is a major bump: a changed
public signature, a new public field on a struct with no `#[non_exhaustive]`, or
behaviour that now rejects input previously accepted. Decide before publishing —
it cannot be corrected afterwards.

---

## 2. Pre-flight

```bash
cargo fmt --check
cargo clippy --workspace --all-targets
cargo test --workspace

# No yanked dependencies in the lock:
cargo update --dry-run 2>&1 | grep -i yank
```

If that last one names a package, update just it — `cargo update -p <name>` —
rather than updating everything. `Cargo.lock` is not shipped inside a library's
`.crate` file, so a yanked entry never reaches consumers; it only warns on every
`cargo publish` and makes local builds fragile.

---

## 3. Dry-run — only the first crate can be checked

```bash
cargo publish -p adminx-core --dry-run
```

A dry run packages and compiles the crate exactly as crates.io would, then
aborts before uploading. Because it never uploads, the new `adminx-core` never
reaches the index — so dry-running **anything downstream fails**, on a perfectly
healthy workspace:

```
error: failed to prepare local package for uploading
Caused by:
  failed to select a version for the requirement `adminx-core = "^3.1.2"`
  candidate versions found which didn't match: 3.1.0, 3.0.0, ...
```

That is expected, not a defect. Cargo cannot dry-run a whole workspace release.
Verify `adminx-core`, then publish for real in order — each real publish makes
the next one resolvable.

---

## 4. Publish in order

Package names are the **full** `adminx-*` names. `cargo publish -p rbac` fails
with `package ID specification 'rbac' did not match any packages`.

```bash
cd crates/adminx-suite

for c in adminx-core \
         adminx-rbac adminx-audit adminx-attachments adminx-search adminx-seaorm adminx-mongo \
         adminx-cloud \
         adminx-actix adminx-axum \
         adminx; do
  echo "── $c"
  cargo publish -p "$c" || { echo "STOPPED at $c"; break; }
done
```

`cargo publish` waits for each crate to appear in the index before returning, so
the next one resolves. Two messages that look alarming but are not:

- `warning: timed out waiting for <crate> to be available in registry` — the
  **wait** gave up, not the upload. The crate says `Uploaded` above it and is
  live. Carry on.
- A genuine `failed to select a version` on a crate whose dependency you just
  published — index propagation. Wait a minute and re-run that one crate.

---

## 5. Verify

Confirm all 11 landed on the version you intended:

```bash
for c in adminx adminx-core adminx-rbac adminx-audit adminx-attachments \
         adminx-cloud adminx-search adminx-seaorm adminx-mongo adminx-actix adminx-axum; do
  printf "  %-20s " "$c"
  curl -s "https://crates.io/api/v1/crates/$c" -H 'User-Agent: adminx-release' \
    | python3 -c "import json,sys; print(json.load(sys.stdin)['crate']['max_version'])"
done
```

Then resolve the facade from a scratch project, so you are testing the published
artifacts rather than your working tree:

```bash
cargo new /tmp/adminx-check && cd /tmp/adminx-check
cargo add adminx --features axum,seaorm
cargo add tokio --features full
cargo add axum@0.8 serde_json async-trait
cargo build
```

Check the docs built at <https://docs.rs/adminx> — docs.rs uses the
`features = ["axum", "seaorm"]` set from the facade's
`[package.metadata.docs.rs]`.

Finally, repoint any consumer still on a local `path` dependency (Ritam's
`apps/admin/Cargo.toml`, for instance) at the published version and rebuild.

---

## Notes

- **Irreversible.** A published `name@version` can never be overwritten or truly
  deleted — only *yanked*, which hides it from new resolutions without freeing
  the number. Double-check the version before each `cargo publish`.
- **Yanking.** To retract a bad release: `cargo yank --version 3.1.2 adminx`
  (`--undo` reverses it). With lockstep versioning a bad release usually means
  yanking all 11.
- **Old versions stay.** Publishing never removes what came before. Users pinned
  to an older major stay there until they opt in.
- **Path dependencies do not publish.** Any `{ path = "..." }` without a
  `version` is rejected. `adminx-search` depends on `searchez` — make sure that
  is a registry version, not a path, before step 4.
- **LICENSE files (optional).** Every crate declares `license = "MIT"`, which
  satisfies crates.io. Add a `LICENSE` file per crate if you want it bundled in
  the package tarball.

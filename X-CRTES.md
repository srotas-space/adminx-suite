cargo publish -p adminx-core --dry-run
cargo publish -p adminx-seaorm --dry-run
cargo publish -p adminx-mongo --dry-run
cargo publish -p adminx-axum --dry-run
cargo publish -p adminx-actix --dry-run
cargo publish -p adminx --dry-run
cargo publish -p rbac --dry-run
cargo publish -p audit --dry-run
cargo publish -p attachments --dry-run
cargo publish -p search --dry-run
cargo publish -p cloud --dry-run


3. Publish in order (from the adminx-suite/ dir):
cargo publish -p adminx-core
cargo publish -p adminx-seaorm
cargo publish -p adminx-mongo
cargo publish -p adminx-axum
cargo publish -p adminx-actix
cargo publish -p adminx-rbac
cargo publish -p adminx-audit
cargo publish -p adminx-attachments
cargo publish -p adminx-search
cargo publish -p adminx-cloud
cargo publish -p adminx



           adminx-actix adminx-axum \
           adminx
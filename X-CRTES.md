cargo publish -p adminx-core --dry-run
cargo publish -p adminx-seaorm --dry-run
cargo publish -p adminx-mongo --dry-run
cargo publish -p adminx-axum --dry-run
cargo publish -p adminx-actix --dry-run
cargo publish -p adminx --dry-run

3. Publish in order (from the adminx-suite/ dir):
cargo publish -p adminx-core
cargo publish -p adminx-seaorm
cargo publish -p adminx-mongo
cargo publish -p adminx-axum
cargo publish -p adminx-actix
cargo publish -p adminx          # the facade — publish LAST
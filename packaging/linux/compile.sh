#!/bin/sh
# Run in the project development container, as its unprivileged user.
set -eu
cd "$(dirname "$0")/../.."
export PATH=/opt/sdmflow-development/rust/bin:$PATH
export CARGO_HOME=/opt/sdmflow-development/cargo
export CARGO_TARGET_DIR=/opt/sdmflow-development/target
export CARGO_BUILD_JOBS=5
tag=${1:-build}
case "$tag" in ''|*[!a-zA-Z0-9_.-]*) exit 2;; esac
dest="/opt/sdmflow-development/build-$tag"
[ ! -e "$dest" ] || { echo "Build context already exists: $dest" >&2; exit 2; }
cargo clippy --offline --locked -p sdmflow-server --no-deps --all-targets -- -D warnings
cargo build --offline --locked --target x86_64-unknown-linux-musl --release -p sdmflow-server
sh packaging/linux/context.sh "$dest" "$CARGO_TARGET_DIR/x86_64-unknown-linux-musl/release/sdmflow-server"

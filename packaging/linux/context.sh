#!/bin/sh
set -eu
# Prepare a minimal build context inside the development container.
if [ -x /opt/sdmflow-development/rust/bin/cargo ]; then
  export PATH=/opt/sdmflow-development/rust/bin:$PATH
  export CARGO_HOME=/opt/sdmflow-development/cargo
fi
destination=$1
binary=$2
test -x "$binary"
mkdir -p "$destination/rootfs/opt/sdmflow" "$destination/rootfs/storage" "$destination/rootfs/tmp"
chmod 1777 "$destination/rootfs/storage" "$destination/rootfs/tmp"
install -m 755 "$binary" "$destination/rootfs/opt/sdmflow/sdmflow-server"
install -m 644 packaging/linux/runtime.Dockerfile "$destination/Dockerfile"
python3 packaging/linux/notices.py "$destination/rootfs/opt/sdmflow/licenses"
sha256sum "$binary"

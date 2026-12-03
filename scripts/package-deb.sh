#!/usr/bin/env bash
# Build the gitk-rs Debian package in a container.
#
#   scripts/package-deb.sh        # -> target/debian/gitk-rs_<version>-1_amd64.deb
#
# The package is built on Ubuntu 20.04 (glibc 2.31, see packaging/deb/Dockerfile)
# so it installs on Ubuntu 20.04 and later and Debian 11 and later.
#
# The Maintainer field comes from DEB_MAINTAINER ("Name <email>") or, when that
# is unset, from `git config user.name` and `user.email`.
set -euo pipefail

IMAGE="${GITK_RS_DEB_IMAGE:-gitk-rs-deb}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

maintainer="${DEB_MAINTAINER:-}"
if [[ -z "$maintainer" ]]; then
    name="$(git -C "$ROOT" config user.name || true)"
    email="$(git -C "$ROOT" config user.email || true)"
    if [[ -z "$name" || -z "$email" ]]; then
        echo "error: set DEB_MAINTAINER=\"Name <email>\" (or git config user.name and user.email)" >&2
        exit 1
    fi
    maintainer="$name <$email>"
fi

# Debian requires a changelog; its entry names the maintainer, so write it here.
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$ROOT/Cargo.toml" | head -n 1)"
mkdir -p "$ROOT/target/debian"
cat > "$ROOT/target/debian/changelog" <<CHANGELOG
gitk-rs ($version-1) unstable; urgency=medium

  * Release $version.

 -- $maintainer  $(LC_ALL=C date -u '+%a, %d %b %Y %H:%M:%S +0000')
CHANGELOG

docker build -q -t "$IMAGE" "$ROOT/packaging/deb" >/dev/null

# A separate target directory: Cargo would otherwise reuse release binaries
# built by the (newer glibc) development image.
docker run --rm \
    --user "$(id -u):$(id -g)" \
    -e HOME=/tmp \
    -e CARGO_TARGET_DIR=/work/target/deb-build \
    -v "$ROOT:/work" \
    -v gitk-rs-cargo-registry:/usr/local/cargo/registry \
    -w /work \
    "$IMAGE" \
    cargo deb --locked --maintainer "$maintainer" --output target/debian "$@"

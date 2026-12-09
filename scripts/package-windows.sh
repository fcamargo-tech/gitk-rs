#!/usr/bin/env bash
# Build the gitk-rs installer for Windows in a container.
#
#   scripts/package-windows.sh                 # -> target/windows/gitk-rs_<version>_x64-setup.exe
#   scripts/package-windows.sh cargo clippy …  # any command, in the same container
#
# gitk-rs is cross-compiled for x86_64-pc-windows-gnu with MinGW-w64, and the
# installer is built with NSIS (see packaging/windows), so no Windows machine
# is needed.
#
# The installer holds two copies of the program: gitk-rs.exe, a GUI program,
# and gitk-rs.com, the same program marked as a console program, which cmd
# and PowerShell prefer to gitk-rs.exe (see src/detach/windows.rs).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET=x86_64-pc-windows-gnu

# Marks the Windows program $1 as a console program: the Subsystem field of
# its PE optional header, 2 (GUI) for gitk-rs.exe, becomes 3 (console).
make_console_program() {
    local pe offset
    pe="$(od -An -tu4 -j60 -N4 "$1" | tr -d ' ')"
    # The PE signature (4 bytes) and the COFF header (20) come before the
    # optional header, in which the Subsystem field is at 68.
    offset=$((pe + 4 + 20 + 68))
    if [[ "$(od -An -tu2 -j"$offset" -N2 "$1" | tr -d ' ')" != 2 ]]; then
        echo "error: $1 is not a Windows GUI program" >&2
        exit 1
    fi
    printf '\003' | dd of="$1" bs=1 seek="$offset" conv=notrunc status=none
}

# Inside the container: build the program and the installer.
build() {
    local version="$1"
    local out=target/windows stage=target/windows/stage
    cargo build --release --locked --target "$TARGET"
    if ! head -c 4 assets/icons/gitk-rs.ico | od -An -tx1 | grep -q '00 00 01 00'; then
        echo "error: assets/icons/gitk-rs.ico is not an icon: fetch it with git lfs pull" >&2
        exit 1
    fi
    rm -rf "$stage"
    mkdir -p "$stage"
    cp "$CARGO_TARGET_DIR/$TARGET/release/gitk-rs.exe" "$stage/"
    cp "$stage/gitk-rs.exe" "$stage/gitk-rs.com"
    make_console_program "$stage/gitk-rs.com"
    # Notepad and the installer's license page want CRLF line ends.
    sed 's/$/\r/' LICENSE > "$stage/LICENSE.txt"
    sed 's/$/\r/' assets/fonts/LICENSE-DejaVu.txt > "$stage/LICENSE-DejaVu.txt"
    cp README.md assets/icons/gitk-rs.ico packaging/windows/path.ps1 \
        packaging/windows/gitk.ps1 packaging/windows/gitk "$stage/"
    # VIProductVersion wants four numbers: 1.2.3-rc1 gives 1.2.3.0.
    makensis -V2 -NOCD \
        -DVERSION="$version" -DVERSION4="${version%%-*}.0" \
        -DSTAGE="$stage" -DOUTFILE="$out/gitk-rs_${version}_x64-setup.exe" \
        packaging/windows/gitk-rs.nsi
    echo "$out/gitk-rs_${version}_x64-setup.exe"
}

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$ROOT/Cargo.toml" | head -n 1)"

if [[ "${GITK_RS_IN_CONTAINER:-}" == 1 ]]; then
    build "$version"
    exit
fi

IMAGE="${GITK_RS_WINDOWS_IMAGE:-gitk-rs-windows}"
docker build -q -t "$IMAGE" "$ROOT/packaging/windows" >/dev/null

command=("$@")
[[ ${#command[@]} -gt 0 ]] || command=(scripts/package-windows.sh)
# A separate target directory, as for the Debian package.
exec docker run --rm \
    --user "$(id -u):$(id -g)" \
    -e HOME=/tmp \
    -e GITK_RS_IN_CONTAINER=1 \
    -e CARGO_TARGET_DIR=/work/target/windows-build \
    -v "$ROOT:/work" \
    -v gitk-rs-cargo-registry:/usr/local/cargo/registry \
    -v gitk-rs-cargo-git:/usr/local/cargo/git \
    -w /work \
    "$IMAGE" \
    "${command[@]}"

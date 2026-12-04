#!/usr/bin/env bash
# Run a command inside the gitk-rs development container.
#
#   scripts/dev.sh cargo build --release
#   scripts/dev.sh cargo test
#   scripts/dev.sh run [gitk args...]     # build + launch the GUI on the host display
#   scripts/dev.sh shell                  # interactive shell
#
# The source tree is mounted at /work and the container runs as the calling
# user, so build artifacts in target/ stay owned by you. Cargo's registry is
# cached in a named Docker volume.
set -euo pipefail

IMAGE="${GITK_RS_IMAGE:-gitk-rs-dev}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REPO="${GITK_RS_REPO:-$PWD}"

# Keep the image in step with the Dockerfile (a no-op when nothing changed).
docker build -q -t "$IMAGE" "$ROOT" >/dev/null

args=(
    --rm
    --user "$(id -u):$(id -g)"
    -e HOME=/tmp
    -e CARGO_TARGET_DIR=/work/target
    -v "$ROOT:/work"
    -v gitk-rs-cargo-registry:/usr/local/cargo/registry
    -v gitk-rs-cargo-git:/usr/local/cargo/git
    -w /work
)

# Forward the host display (X11 and, when present, Wayland / WSLg).
display_args() {
    # Use the host's cursor theme and size when it sets them.
    local var
    for var in XCURSOR_THEME XCURSOR_SIZE; do
        [[ -n "${!var:-}" ]] && args+=(-e "$var=${!var}")
    done
    if [[ -n "${DISPLAY:-}" && -d /tmp/.X11-unix ]]; then
        args+=(-e DISPLAY="$DISPLAY" -v /tmp/.X11-unix:/tmp/.X11-unix)
    fi
    if [[ -d /mnt/wslg ]]; then
        args+=(-v /mnt/wslg:/mnt/wslg -e XDG_RUNTIME_DIR=/mnt/wslg/runtime-dir)
        [[ -n "${WAYLAND_DISPLAY:-}" ]] && args+=(-e WAYLAND_DISPLAY="$WAYLAND_DISPLAY")
    elif [[ -n "${WAYLAND_DISPLAY:-}" && -n "${XDG_RUNTIME_DIR:-}" ]]; then
        args+=(-e WAYLAND_DISPLAY="$WAYLAND_DISPLAY" -e XDG_RUNTIME_DIR=/tmp/xdg
               -v "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY:/tmp/xdg/$WAYLAND_DISPLAY")
    fi
}

case "${1:-shell}" in
    shell)
        exec docker run -it "${args[@]}" "$IMAGE" bash
        ;;
    run)
        shift
        display_args
        # Mount the repository to browse (defaults to the current directory).
        args+=(-v "$REPO:/repo" -w /repo)
        exec docker run -it "${args[@]}" "$IMAGE" \
            bash -c 'cargo build --release --manifest-path /work/Cargo.toml && exec /work/target/release/gitk-rs --foreground "$@"' \
            gitk-rs "$@"
        ;;
    *)
        exec docker run "${args[@]}" "$IMAGE" "$@"
        ;;
esac

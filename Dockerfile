# Development / build image for gitk-rs.
#
# Contains the Rust toolchain plus everything needed to build and run an
# eframe (egui) application on Linux, so the host machine only needs Docker.
# See scripts/dev.sh for the wrapper that mounts the source tree.

ARG RUST_VERSION=1.100
FROM rust:${RUST_VERSION}-slim-bookworm

# Runtime libraries loaded (dlopen) by winit/glutin for X11, Wayland and GL,
# plus git (gitk-rs shells out to it) and a few tools for headless GUI checks.
# A Wayland client draws its own mouse cursors from a cursor theme, so without
# adwaita-icon-theme the resize/hand cursors fall back to a plain arrow.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        git \
        pkg-config \
        libx11-6 libxcursor1 libxrandr2 libxi6 libxext6 libxfixes3 \
        libxkbcommon0 libxkbcommon-x11-0 \
        libwayland-client0 libwayland-cursor0 libwayland-egl1 \
        libegl1 libgl1 libgl1-mesa-dri \
        adwaita-icon-theme \
        fonts-dejavu-core \
        xvfb xdotool imagemagick \
    && rm -rf /var/lib/apt/lists/*

RUN rustup component add clippy rustfmt

# Let any uid write to the cargo registry/git caches (the container runs as
# the host user so files in target/ are not owned by root). A named volume
# mounted here inherits these permissions on first use.
RUN mkdir -p /usr/local/cargo/registry /usr/local/cargo/git \
    && chmod -R a+rwX /usr/local/cargo

ENV CARGO_TERM_COLOR=always

WORKDIR /work

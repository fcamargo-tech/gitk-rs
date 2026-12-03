# Image that builds the gitk-rs .deb.
#
# It is based on an old distribution on purpose: the binary only works with
# the glibc it was linked against or newer, so building on Ubuntu 20.04
# (glibc 2.31) gives a package that installs on Ubuntu 20.04+ and Debian 11+.
FROM ubuntu:20.04

ARG RUST_VERSION=1.100
ARG CARGO_DEB_VERSION=3

ENV DEBIAN_FRONTEND=noninteractive \
    RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH

# gcc links the binary; dpkg-dev provides dpkg-shlibdeps for $auto depends.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates curl gcc libc6-dev dpkg-dev binutils \
    && rm -rf /var/lib/apt/lists/*

# The container runs as the calling user: the (empty) cache directories must
# be writable, and a named volume mounted on one inherits these permissions.
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --no-modify-path --profile minimal --default-toolchain "$RUST_VERSION" \
    && cargo install --locked cargo-deb --version "^$CARGO_DEB_VERSION" \
    && rm -rf /usr/local/cargo/registry /usr/local/cargo/git \
    && mkdir -p /usr/local/cargo/registry /usr/local/cargo/git \
    && chmod -R a+rwX /usr/local/cargo /usr/local/rustup

WORKDIR /work

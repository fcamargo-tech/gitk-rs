# Image that cross-compiles gitk-rs for Windows and builds its installer.
#
# The program is built for x86_64-pc-windows-gnu with MinGW-w64, and the
# installer with NSIS, so neither Windows nor Visual Studio is needed.
ARG RUST_VERSION=1.100
FROM rust:${RUST_VERSION}-slim-bookworm

# gcc-mingw-w64-x86-64 links the program, and its windres compiles the
# resources (icon, version information, manifest); nsis builds the installer.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        gcc-mingw-w64-x86-64 nsis \
    && rm -rf /var/lib/apt/lists/*

RUN rustup target add x86_64-pc-windows-gnu \
    && rustup component add clippy rustfmt

# Let any uid write to the cargo registry/git caches (the container runs as
# the host user so files in target/ are not owned by root).
RUN mkdir -p /usr/local/cargo/registry /usr/local/cargo/git \
    && chmod -R a+rwX /usr/local/cargo

ENV CARGO_TERM_COLOR=always

WORKDIR /work

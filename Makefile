# Build, check and package gitk-rs.
#
#   make                # release build (target/release/gitk-rs)
#   make check          # rustfmt, clippy and tests, as the release workflow does
#   make run ARGS=--all # build and open the GUI on the host display
#   make deb            # Debian package in target/debian/
#   make install        # build the Debian package and install it with apt
#   make windows        # Windows installer in target/windows/
#   make check-windows  # clippy for Windows (cross-compiled, in its container)
#
# Cargo runs in the development container (scripts/dev.sh), so the host needs
# only Docker. Set CARGO=cargo to use a toolchain on the host instead.

DEV     := scripts/dev.sh
CARGO   ?= $(DEV) cargo
VERSION := $(shell sed -n 's/^version = "\(.*\)"$$/\1/p' Cargo.toml | head -n 1)
DEB     := target/debian/gitk-rs_$(VERSION)-1_amd64.deb

.PHONY: all build test clippy fmt check check-windows run deb install windows clean

all: build

build:
	$(CARGO) build --release --locked

test:
	$(CARGO) test --locked

clippy:
	$(CARGO) clippy --locked --all-targets -- -D warnings

fmt:
	$(CARGO) fmt

check:
	$(CARGO) fmt --check
	$(CARGO) clippy --locked --all-targets -- -D warnings
	$(CARGO) test --locked

check-windows:
	scripts/package-windows.sh cargo clippy --locked --target x86_64-pc-windows-gnu --all-targets -- -D warnings

run:
	$(DEV) run $(ARGS)

deb:
	scripts/package-deb.sh

# --reinstall: a rebuilt package keeps its version, and apt would skip it.
install: deb
	sudo apt install --reinstall ./$(DEB)

windows:
	scripts/package-windows.sh

clean:
	$(CARGO) clean

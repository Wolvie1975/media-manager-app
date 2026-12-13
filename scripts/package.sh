#!/usr/bin/env bash
# Build Media Hub and package it as an RPM on Fedora.
# Needs: cargo install cargo-generate-rpm
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release -p media-manager
rm -f target/generate-rpm/media-manager-*.rpm
cargo generate-rpm -p crates/app

mkdir -p releases
rm -rf release
rm -f releases/media-manager*.rpm releases/SHA256SUMS
cp target/generate-rpm/media-manager-*.rpm releases/
(cd releases && sha256sum media-manager*.rpm > SHA256SUMS)

echo
echo "RPM package built (see releases/INSTALL_FEDORA.md):"
ls -1 releases/media-manager*.rpm releases/SHA256SUMS

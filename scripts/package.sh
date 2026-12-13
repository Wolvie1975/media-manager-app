#!/usr/bin/env bash
# Build Media Hub and package it as an RPM on Fedora.
# Needs: cargo install cargo-generate-rpm
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release -p media-manager
rm -f target/generate-rpm/media-manager-*.rpm
cargo generate-rpm -p crates/app

mkdir -p release
rm -f release/media-manager*.rpm release/SHA256SUMS
cp target/generate-rpm/media-manager-*.rpm release/
(cd release && sha256sum media-manager*.rpm > SHA256SUMS)

echo
echo "RPM package built:"
ls -1 release/media-manager*.rpm release/SHA256SUMS

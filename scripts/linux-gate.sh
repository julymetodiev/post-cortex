#!/usr/bin/env bash
# linux-gate.sh TOOLCHAIN - the Linux part of the gate (scripts/cargo.sh linux), run on a Linux
# host (owner 2026-11-21: a real machine, not a container on the Mac, whose memory cargo doc of
# surrealdb-core ran out of): CI's clippy and cargo doc over the working tree cargo.sh copied to
# ~/pcx-linux-gate/src. TOOLCHAIN is the Mac's rustc version, installed beside the host's default
# toolchain (what else builds there keeps its own). The host's build environment (PROTOC,
# LIBCLANG_PATH, BINDGEN_EXTRA_CLANG_ARGS) is ~/pcx-linux-gate/env, when it has one. The target
# directory ~/pcx-linux-gate/target keeps the next run incremental.
set -u
V=${1:?usage: linux-gate.sh TOOLCHAIN}
export PATH=$HOME/.cargo/bin:$PATH
# shellcheck disable=SC1091
[ -f ~/pcx-linux-gate/env ] && . ~/pcx-linux-gate/env
export CARGO_TARGET_DIR=$HOME/pcx-linux-gate/target
if ! rustup toolchain list | grep -q "^$V-"; then
  rustup toolchain install "$V" --profile minimal --component clippy || exit 1
fi
cd ~/pcx-linux-gate/src || exit 1
cargo +"$V" clippy --locked --workspace --all-features --all-targets --keep-going -- -D warnings &&
  RUSTDOCFLAGS="-D warnings" cargo +"$V" doc --locked --workspace --all-features --no-deps --keep-going

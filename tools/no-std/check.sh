#!/bin/sh
# SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
# SPDX-License-Identifier: MIT
# Check that manyui-core and manyui-gate build as `no_std` with `alloc`, and
# manyui-json without its `std` feature, for a microcontroller without an
# operating system: by default `riscv32imafc-unknown-none-elf` (ESP32-S31:
# no 64-bit atomics, single-precision floats in hardware only). Another
# target may be given as the first argument. Run it from anywhere; it needs
# the target's standard library, for example with
# `rustup target add riscv32imafc-unknown-none-elf`. One `cargo check` per
# crate, so that no other package's features can hide a missing one.
set -eu
target=${1:-riscv32imafc-unknown-none-elf}
cd "$(dirname "$0")/../.."
cargo check --locked -p manyui-core --target "$target"
cargo check --locked -p manyui-gate --target "$target"
cargo check --locked -p manyui-json --no-default-features --target "$target"

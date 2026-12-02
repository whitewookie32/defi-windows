//! Defi for Windows: a Niri-inspired scrollable-tiling window manager, ported from
//! Defi for macOS (MIT, Copyright (c) 2026 Quentin Eude).
//!
//! Everything outside `platform` is plain Rust and runs on any OS, which is how the
//! layout logic is unit-tested and how `--screenshot` and `--self-test` work off Windows.

pub mod anim;
pub mod classify;
pub mod commands;
pub mod config;
pub mod demo;
pub mod geometry;
pub mod keys;
pub mod layout;
pub mod logging;
pub mod parking;
pub mod preview;
pub mod selftest;
pub mod settings;
pub mod state;

#[cfg(windows)]
pub mod platform;

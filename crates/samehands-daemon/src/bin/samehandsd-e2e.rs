//! `samehandsd-e2e.exe`: the **test-only** build of samehandsd (compiled only with the `e2e` cargo
//! feature). It is the same program as samehandsd and shares its logic; it has a distinct name only
//! so it can sit beside the shipping `samehandsd.exe` in the sandbox staging folder. See the
//! `--e2e-input` handling in `samehands_daemon::run` for why this must never be shipped.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

fn main() {
    std::process::exit(samehands_daemon::run());
}

//! `samehands-e2e.exe`. The real work and the sandbox interlock are in the library so the pure
//! logic can be unit-tested; see [`samehands_e2e`].
#![cfg_attr(not(debug_assertions), windows_subsystem = "console")]

fn main() {
    std::process::exit(samehands_e2e::cli_main());
}

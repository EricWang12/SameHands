//! Same Hands' settings app. The library holds everything but the window's start, so that the tests
//! in `tests/` can click through it without a screen.
#![forbid(unsafe_code)]

pub mod app;
pub mod feedback;
mod fonts;
pub mod host;
pub mod icons;
pub mod mix;
pub mod model;
pub mod pictures;
pub mod theme;
pub mod ui;
pub mod words;

//! samehands-config: the one configuration schema (built-in data and user files alike), its
//! diagnostics, precedence, lowering, the generated Scancode Map and `explain`.
//! Pure: no file IO (callers pass text), builds for wasm32.
#![forbid(unsafe_code)]

pub mod builtin;
pub mod compile;
pub mod diag;
pub mod edit;
pub mod explain;
mod impls;
pub mod keyboard;
pub mod labels;
pub mod model;
pub mod parse;
pub mod scancode;
pub mod shortcuts;
pub mod terminals;

pub use compile::{AdvisoryFacts, CompileOutput, HostFacts, compile, describe_binding};
pub use diag::{Diag, Severity, summarize};
pub use model::{FileKind, SourceFile};
pub use scancode::{MapEntry, ScancodeMap};

/// Built-in sources followed by the given user/machine files.
pub fn with_builtins(user_files: Vec<SourceFile>) -> Vec<SourceFile> {
    let mut v = builtin::sources();
    v.extend(user_files);
    v
}

//! The .mp4 encoders, re-exported from the `rendercraft-codec` crate.
//!
//! They live in their own crate on purpose: rav1e's generated code crashes rustc on the
//! windows-msvc target when it shares this (large) crate's codegen units, but compiles
//! cleanly on its own. The rest of the app still refers to everything as `crate::codec::…`.
pub use rendercraft_codec::*;

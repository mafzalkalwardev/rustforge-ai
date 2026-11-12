//! RustForge AI command line client.
//!
//! The client is the piece that lives on the Windows workstation:
//!
//! * [`slicer`]    - tree-sitter based extraction of individual structs/functions.
//! * [`cargo_check`] - `cargo check --message-format=json` runner that keeps only errors.
//! * [`repair`]    - the token saving repair loop (FR-2).
//! * [`client`]    - OpenAI compatible client for the RustForge gateway.

pub mod banner;
pub mod cargo_check;
pub mod client;
pub mod commands;
pub mod config;
pub mod repair;
pub mod slicer;

//! Context Engine core (Phase A; UI integration is
//! Phase C in `crate::context_ui` + app.rs).
//!
//! Pure, platform-independent classification of a piece of text
//! (typically clipboard / selection content) plus the list of
//! actions that make sense for it. No UI code, no Windows APIs,
//! no network, and nothing here ever executes an action: callers
//! receive [`ContextAction`] values describing *what could be
//! done* and decide themselves whether/how to run one.
//!
//! Privacy rules baked into this module:
//! - Sensitive-looking input (tokens, passwords, card numbers,
//!   private keys, ...) is classified [`ContextKind::Sensitive`],
//!   its `normalized`/`preview` are masked, and it gets **no**
//!   actions at all — in particular nothing that would send it
//!   to a browser, a search engine or another app.
//! - Classification is local string inspection only. It never
//!   logs, stores or transmits the input.
//! - Analysis of heuristic kinds (code/address/labelled secrets)
//!   only looks at a bounded prefix, so a huge clipboard payload
//!   cannot make classification slow.
//!
//! Public API (the contract later phases build on):
//! - [`classify`] -> [`Classified`]
//! - [`actions_for`] -> `Vec<`[`ContextAction`]`>`
//! - [`qr::qr_matrix`] for locally generated QR codes.

pub mod actions;
pub mod classify;
pub mod qr;

pub use actions::{actions_for, ActionExecution, ContextAction};
pub use classify::{classify, Classified, ContextKind};

//! `gotowork-core` — the business logic of GoToWork, in Rust, with no UI and no
//! window: it compiles for a headless `cargo test` and is linked into the Tauri
//! host. Everything that decides "is this offer a candidate" lives here.
//!
//! Layout:
//! - `types` — the domain structs, and therefore the contract the UI is
//!   generated from. There is no second copy of these shapes in TypeScript.
//! - `manual` / `sources` / `location` — getting job postings in.
//! - `matcher` / `explain` — scoring them and saying why an offer is not a
//!   candidate.
//! - `provider` / `ai_review` / `ai_highlight` / `chatbot` — the local AI.
//! - `cv` / `ats` — reading a CV and auditing it.
//! - `store` / `run_manager` / `service` — persistence and the search run.

pub mod explain;
pub mod filters;
pub mod hash;
pub mod json_repair;
pub mod location;
pub mod manual;
pub mod matcher;
pub mod provider;
pub mod pipeline;
pub mod run_manager;
pub mod store;
pub mod ats;
pub mod ai_highlight;
pub mod chatbot;
pub mod csv;
pub mod ai_review;
pub mod cv;
/// Shared stubs for tests, including the integration tests under `tests/`.
#[cfg(any(test, feature = "test-util"))]
pub mod test_util;
pub mod sources;
pub mod types;

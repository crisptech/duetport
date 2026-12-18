//! Duetport's logic, kept free of Windows APIs so it runs under plain `cargo test`.

pub mod browser_args;
pub mod history;
pub mod layout;
pub mod likes;
pub mod paths;
pub mod policy;
pub mod protocol;
pub mod search;
pub mod settings;
pub mod state;
pub mod store;
pub mod svc;
pub mod update;

pub use svc::{ServiceConfig, Svc};

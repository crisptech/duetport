//! Duetport's logic, kept free of Windows APIs so it runs under plain `cargo test`.

pub mod browser_args;
pub mod elsewhere;
pub mod history;
pub mod layout;
pub mod likes;
pub mod lyrics;
pub mod matching;
pub mod mixes;
pub mod paths;
pub mod policy;
pub mod popup;
pub mod presence;
pub mod protocol;
pub mod queue;
pub mod search;
pub mod settings;
pub mod sleep;
pub mod state;
pub mod store;
pub mod svc;
pub mod update;

pub use svc::{ServiceConfig, Svc};

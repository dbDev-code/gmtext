//! Gmtext core library crate.
//!
//! Exposes the UI-independent text engine, Markdown GFM parser & sync module,
//! trilingual i18n string tables, and preference persistence store.

pub mod bookmarks;
pub mod config;
pub mod engine;
pub mod file_assoc;
pub mod git;
pub mod i18n;
pub mod markdown;
pub mod pathnorm;
pub mod session;
pub mod single_instance;
pub mod updater;

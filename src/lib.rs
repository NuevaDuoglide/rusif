//! Rusif: local-first DNS diagnostics.
use critical_section as _;

pub mod api;
pub mod cli;
pub mod config;
pub mod dns;
pub mod engine;
pub mod error;
pub mod models;
pub mod report;

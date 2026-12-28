//! Bowties core domain logic.
//!
//! Pure business logic for the Bowties LCC configuration tool, free of any
//! Tauri or UI framework dependency.  Extracted so that domain modules can be
//! unit-tested with plain `cargo test`.

pub mod automaton;
pub mod behavior_templates;
pub mod board_compare;
pub mod bowtie;
pub mod channel_events;
pub mod facility_check;
pub mod field_codec;
pub mod node_key;
pub mod panel;
pub mod layout;
pub mod managed_fields;
pub mod memory_image;
pub mod node_tree;
pub mod node_proxy;
pub mod node_registry;
pub mod placeholder;
pub mod profile;
pub mod readings;
pub mod reread;
pub mod signaling;
pub mod sync;

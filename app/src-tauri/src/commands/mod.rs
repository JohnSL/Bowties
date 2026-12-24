//! Tauri commands for LCC operations
//!
//! This module organizes all Tauri commands by functional area.

pub mod discovery;
pub mod cdi;
pub mod bowties;
pub mod board_write;
pub mod behavior_templates;
pub mod channel_events;
pub mod channels;
pub mod connector_profiles;
pub mod connection;
pub mod facilities;
pub mod facility_seed;
pub mod layout_capture;
pub mod layout_drafts;
pub mod placeholders;
pub mod reread;
pub mod startup;
pub mod sync_panel;
#[cfg(test)]
pub(crate) mod test_support;

// Re-export all commands for easy registration
pub use discovery::*;
pub use cdi::*;
pub use bowties::*;
pub use board_write::*;
pub use behavior_templates::*;
pub use channels::*;
pub use connector_profiles::*;
pub use connection::*;
pub use facilities::*;
pub use facility_seed::*;
pub use layout_capture::*;
pub use layout_drafts::*;
pub use placeholders::*;
pub use reread::*;
pub use startup::*;
pub use sync_panel::*;

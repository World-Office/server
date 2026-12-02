//! Engine operations modules for the WO editor host.
//!
//! This module provides backend-only engine operations without any UI integration.

pub mod plugins;

pub use plugins::{
    PluginId, PluginInfo, PluginRegistry, PluginState,
};

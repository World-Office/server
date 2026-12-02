//! Plugin registry with lifecycle management for the WO editor host.
//!
//! This module provides a backend-only plugin host registry that tracks plugin state
//! (loaded, enabled, disabled) without any UI integration.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Unique identifier for a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PluginId(String);

impl PluginId {
    /// Create a new plugin ID from a string.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

/// State of a plugin in the registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginState {
    /// Plugin has been loaded but not enabled.
    Loaded,
    /// Plugin is loaded and enabled.
    Enabled,
    /// Plugin is loaded but disabled.
    Disabled,
    /// Plugin has been unloaded.
    Unloaded,
}

/// Information about a registered plugin.
#[derive(Debug, Clone)]
pub struct PluginInfo {
    pub id: PluginId,
    pub name: String,
    pub version: String,
    pub state: PluginState,
}

impl PluginInfo {
    pub fn new(id: PluginId, name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            version: version.into(),
            state: PluginState::Loaded,
        }
    }
}

/// Plugin registry that manages plugin lifecycle.
#[derive(Debug, Default)]
pub struct PluginRegistry {
    plugins: Arc<RwLock<HashMap<PluginId, PluginInfo>>>,
}

impl PluginRegistry {
    /// Create a new empty plugin registry.
    pub fn new() -> Self {
        Self {
            plugins: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Load a plugin into the registry.
    pub fn load(&self, id: PluginId, name: impl Into<String>, version: impl Into<String>) -> bool {
        let mut plugins = self.plugins.write().unwrap();
        if plugins.contains_key(&id) {
            return false;
        }
        plugins.insert(id.clone(), PluginInfo::new(id, name, version));
        true
    }

    /// Unload a plugin from the registry.
    pub fn unload(&self, id: &PluginId) -> bool {
        let mut plugins = self.plugins.write().unwrap();
        plugins.remove(id).is_some()
    }

    /// Enable a loaded plugin.
    pub fn enable(&self, id: &PluginId) -> bool {
        let mut plugins = self.plugins.write().unwrap();
        if let Some(info) = plugins.get_mut(id) {
            match info.state {
                PluginState::Loaded | PluginState::Disabled => {
                    info.state = PluginState::Enabled;
                    true
                }
                _ => false,
            }
        } else {
            false
        }
    }

    /// Disable a loaded plugin.
    pub fn disable(&self, id: &PluginId) -> bool {
        let mut plugins = self.plugins.write().unwrap();
        if let Some(info) = plugins.get_mut(id) {
            match info.state {
                PluginState::Enabled => {
                    info.state = PluginState::Disabled;
                    true
                }
                _ => false,
            }
        } else {
            false
        }
    }

    /// Get the state of a plugin.
    pub fn get_state(&self, id: &PluginId) -> Option<PluginState> {
        let plugins = self.plugins.read().unwrap();
        plugins.get(id).map(|info| info.state.clone())
    }

    /// Check if a plugin is loaded.
    pub fn is_loaded(&self, id: &PluginId) -> bool {
        let plugins = self.plugins.read().unwrap();
        plugins.contains_key(id)
    }

    /// Check if a plugin is enabled.
    pub fn is_enabled(&self, id: &PluginId) -> bool {
        self.get_state(id) == Some(PluginState::Enabled)
    }

    /// Check if a plugin is disabled.
    pub fn is_disabled(&self, id: &PluginId) -> bool {
        self.get_state(id) == Some(PluginState::Disabled)
    }

    /// Get information about a plugin.
    pub fn get_info(&self, id: &PluginId) -> Option<PluginInfo> {
        let plugins = self.plugins.read().unwrap();
        plugins.get(id).cloned()
    }

    /// List all loaded plugins.
    pub fn list_plugins(&self) -> Vec<PluginInfo> {
        let plugins = self.plugins.read().unwrap();
        plugins.values().cloned().collect()
    }

    /// Count the number of loaded plugins.
    pub fn count(&self) -> usize {
        let plugins = self.plugins.read().unwrap();
        plugins.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test that a dummy plugin can be loaded, enabled, and disabled.
    #[test]
    fn test_plugin_lifecycle() {
        let registry = PluginRegistry::new();
        let plugin_id = PluginId::new("test-plugin");

        // Initially not loaded
        assert!(!registry.is_loaded(&plugin_id));

        // Load the plugin
        let loaded = registry.load(plugin_id.clone(), "Test Plugin", "1.0.0");
        assert!(loaded, "Plugin should be loaded");
        assert!(registry.is_loaded(&plugin_id));
        assert_eq!(registry.get_state(&plugin_id), Some(PluginState::Loaded));

        // Enable the plugin
        let enabled = registry.enable(&plugin_id);
        assert!(enabled, "Plugin should be enabled");
        assert!(registry.is_enabled(&plugin_id));
        assert_eq!(registry.get_state(&plugin_id), Some(PluginState::Enabled));

        // Disable the plugin
        let disabled = registry.disable(&plugin_id);
        assert!(disabled, "Plugin should be disabled");
        assert!(!registry.is_enabled(&plugin_id));
        assert!(registry.is_disabled(&plugin_id));
        assert_eq!(registry.get_state(&plugin_id), Some(PluginState::Disabled));

        // Unload the plugin
        let unloaded = registry.unload(&plugin_id);
        assert!(unloaded, "Plugin should be unloaded");
        assert!(!registry.is_loaded(&plugin_id));
    }

    #[test]
    fn test_load_already_loaded_plugin() {
        let registry = PluginRegistry::new();
        let plugin_id = PluginId::new("duplicate-plugin");

        // Load the plugin
        let loaded1 = registry.load(plugin_id.clone(), "Plugin", "1.0.0");
        assert!(loaded1);

        // Try to load again - should return false
        let loaded2 = registry.load(plugin_id.clone(), "Plugin", "1.0.0");
        assert!(!loaded2);

        // Should still be loaded
        assert!(registry.is_loaded(&plugin_id));
        assert_eq!(registry.count(), 1);
    }

    #[test]
    fn test_enable_disable_not_loaded_plugin() {
        let registry = PluginRegistry::new();
        let plugin_id = PluginId::new("not-loaded");

        // Try to enable non-existent plugin - should return false
        assert!(!registry.enable(&plugin_id));

        // Try to disable non-existent plugin - should return false
        assert!(!registry.disable(&plugin_id));

        // State should be None
        assert_eq!(registry.get_state(&plugin_id), None);
    }

    #[test]
    fn test_list_plugins() {
        let registry = PluginRegistry::new();

        // Load multiple plugins
        registry.load(PluginId::new("plugin-a"), "Plugin A", "1.0.0");
        registry.load(PluginId::new("plugin-b"), "Plugin B", "2.0.0");
        registry.load(PluginId::new("plugin-c"), "Plugin C", "3.0.0");

        // Enable some
        registry.enable(&PluginId::new("plugin-a"));
        registry.disable(&PluginId::new("plugin-b"));

        let plugins = registry.list_plugins();
        assert_eq!(plugins.len(), 3);

        // Check states
        let a_state = plugins.iter().find(|p| p.id == PluginId::new("plugin-a"))
            .map(|p| p.state.clone());
        assert_eq!(a_state, Some(PluginState::Enabled));

        let b_state = plugins.iter().find(|p| p.id == PluginId::new("plugin-b"))
            .map(|p| p.state.clone());
        assert_eq!(b_state, Some(PluginState::Disabled));

        let c_state = plugins.iter().find(|p| p.id == PluginId::new("plugin-c"))
            .map(|p| p.state.clone());
        assert_eq!(c_state, Some(PluginState::Loaded));
    }

    #[test]
    fn test_plugin_info() {
        let registry = PluginRegistry::new();
        let plugin_id = PluginId::new("info-test");

        registry.load(plugin_id.clone(), "Info Test", "1.2.3");

        let info = registry.get_info(&plugin_id);
        assert!(info.is_some());

        let info = info.unwrap();
        assert_eq!(info.id, plugin_id);
        assert_eq!(info.name, "Info Test");
        assert_eq!(info.version, "1.2.3");
        assert_eq!(info.state, PluginState::Loaded);
    }
}

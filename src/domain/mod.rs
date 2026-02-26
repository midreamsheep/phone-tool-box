mod capability;
mod error;
mod event;
mod plugin;

pub use capability::{CapabilityDescriptor, host_capabilities};
pub use error::AppError;
pub use event::EventEnvelope;
pub use plugin::{CapabilityMode, PluginManifest, default_plugins};

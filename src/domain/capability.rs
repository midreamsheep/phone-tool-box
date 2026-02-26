use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct CapabilityDescriptor {
    pub capability: String,
    pub actions: Vec<String>,
}

pub fn host_capabilities() -> Vec<CapabilityDescriptor> {
    vec![CapabilityDescriptor {
        capability: "hotkey".to_string(),
        actions: vec!["register".to_string(), "unregister".to_string()],
    }]
}

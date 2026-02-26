use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CapabilityMode {
    Host,
    #[serde(rename = "self")]
    #[default]
    SelfManaged,
    Mixed,
}

/// 插件前端能力描述：
/// - `entry`/`route` 兼容早期单页模式；
/// - `pages` 支持一个插件暴露多个分页（主页按该集合聚合与分页）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PluginFrontend {
    pub entry: Option<String>,
    pub route: Option<String>,
    #[serde(default)]
    pub pages: Vec<PluginPageManifest>,
}

/// 插件分页清单（由插件声明可展示页面）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PluginPageManifest {
    pub id: String,
    pub title: String,
    pub route: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub capability_mode: CapabilityMode,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub actions: Vec<String>,
    #[serde(default)]
    pub frontend: PluginFrontend,
    #[serde(default)]
    pub backend: PluginBackend,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PluginBackend {
    pub entry: Option<String>,
    pub api_namespace: Option<String>,
}

impl PluginManifest {
    pub fn supports_action(&self, action: &str) -> bool {
        self.actions.is_empty() || self.actions.iter().any(|it| it == action)
    }
}

pub fn default_plugins() -> Vec<PluginManifest> {
    vec![
        PluginManifest {
            id: "hotkey-control".to_string(),
            name: "快捷键控制".to_string(),
            version: "0.1.0".to_string(),
            capability_mode: CapabilityMode::Host,
            permissions: vec!["hotkey.control".to_string()],
            actions: vec![
                "hotkey.register".to_string(),
                "hotkey.unregister".to_string(),
            ],
            frontend: PluginFrontend {
                entry: Some("frontend/index.html".to_string()),
                route: Some("/plugins/hotkey-control".to_string()),
                pages: vec![PluginPageManifest {
                    id: "main".to_string(),
                    title: "快捷键控制".to_string(),
                    route: Some("/plugins/hotkey-control".to_string()),
                    description: Some("注册或解绑系统级快捷键".to_string()),
                    order: 10,
                }],
                ..PluginFrontend::default()
            },
            backend: PluginBackend::default(),
        },
        PluginManifest {
            id: "clipboard-sync".to_string(),
            name: "剪贴板同步".to_string(),
            version: "0.1.0".to_string(),
            capability_mode: CapabilityMode::SelfManaged,
            permissions: vec!["clipboard.read".to_string(), "clipboard.write".to_string()],
            actions: vec![
                "clipboard.get".to_string(),
                "clipboard.set".to_string(),
                "clipboard.subscribe".to_string(),
            ],
            frontend: PluginFrontend {
                entry: Some("frontend/index.html".to_string()),
                route: Some("/plugins/clipboard-sync".to_string()),
                pages: vec![PluginPageManifest {
                    id: "main".to_string(),
                    title: "剪贴板同步".to_string(),
                    route: Some("/plugins/clipboard-sync".to_string()),
                    description: Some("双向同步电脑与 Android 剪贴板".to_string()),
                    order: 20,
                }],
                ..PluginFrontend::default()
            },
            backend: PluginBackend {
                entry: Some("plugins/clipboard-sync/bin/windows-x86_64/plugin.exe".to_string()),
                api_namespace: Some("clipboard".to_string()),
            },
        },
        PluginManifest {
            id: "volume-control".to_string(),
            name: "音频控制".to_string(),
            version: "0.1.0".to_string(),
            capability_mode: CapabilityMode::SelfManaged,
            permissions: vec!["audio.control".to_string()],
            actions: vec![
                "audio.get_volume".to_string(),
                "audio.set_volume".to_string(),
                "audio.toggle_mute".to_string(),
            ],
            frontend: PluginFrontend {
                entry: Some("frontend/index.html".to_string()),
                route: Some("/plugins/volume-control".to_string()),
                pages: vec![PluginPageManifest {
                    id: "main".to_string(),
                    title: "音频控制".to_string(),
                    route: Some("/plugins/volume-control".to_string()),
                    description: Some("查看与调整系统音量/静音状态".to_string()),
                    order: 30,
                }],
                ..PluginFrontend::default()
            },
            backend: PluginBackend {
                entry: Some("plugins/volume-control/bin/windows-x86_64/plugin.exe".to_string()),
                api_namespace: Some("audio".to_string()),
            },
        },
        PluginManifest {
            id: "media-control".to_string(),
            name: "媒体控制".to_string(),
            version: "0.1.0".to_string(),
            capability_mode: CapabilityMode::SelfManaged,
            permissions: vec!["media.control".to_string()],
            actions: vec![
                "media.play_pause".to_string(),
                "media.previous".to_string(),
                "media.next".to_string(),
            ],
            frontend: PluginFrontend {
                entry: Some("frontend/index.html".to_string()),
                route: Some("/plugins/media-control".to_string()),
                pages: vec![PluginPageManifest {
                    id: "main".to_string(),
                    title: "媒体控制".to_string(),
                    route: Some("/plugins/media-control".to_string()),
                    description: Some("播放/暂停、上一首、下一首".to_string()),
                    order: 40,
                }],
                ..PluginFrontend::default()
            },
            backend: PluginBackend {
                entry: Some("plugins/media-control/bin/windows-x86_64/plugin.exe".to_string()),
                api_namespace: Some("media".to_string()),
            },
        },
    ]
}

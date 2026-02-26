use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::RwLock,
};

use async_trait::async_trait;
use tracing::warn;

use crate::{
    domain::{AppError, PluginManifest, default_plugins},
    ports::PluginRegistryPort,
};

/// 插件注册表（内存实现）。
///
/// 加载策略：
/// 1. 扫描 `<plugin_root>/*/plugin.json`；
/// 2. 若目录为空或加载失败，回退到内置默认插件清单；
/// 3. 只做轻量 manifest 解析，具体插件进程启动由后续阶段实现。
pub struct InMemoryPluginRegistry {
    plugin_root: PathBuf,
    plugins: RwLock<HashMap<String, PluginManifest>>,
}

impl InMemoryPluginRegistry {
    pub fn load_or_default(plugin_root: &str) -> anyhow::Result<Self> {
        let root = PathBuf::from(plugin_root);
        let loaded = load_manifests_from_dir(&root)?;

        let plugins = if loaded.is_empty() {
            default_plugins()
                .into_iter()
                .map(|p| (p.id.clone(), p))
                .collect()
        } else {
            loaded.into_iter().map(|p| (p.id.clone(), p)).collect()
        };

        Ok(Self {
            plugin_root: root,
            plugins: RwLock::new(plugins),
        })
    }
}

fn load_manifests_from_dir(root: &Path) -> anyhow::Result<Vec<PluginManifest>> {
    if !root.exists() {
        return Ok(Vec::new());
    }

    let mut manifests = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }

        let manifest_path = path.join("plugin.json");
        if !manifest_path.exists() {
            continue;
        }

        match fs::read(&manifest_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<PluginManifest>(&bytes).ok())
        {
            Some(plugin) => manifests.push(plugin),
            None => warn!(path = %manifest_path.display(), "插件清单解析失败，已跳过"),
        }
    }

    Ok(manifests)
}

#[async_trait]
impl PluginRegistryPort for InMemoryPluginRegistry {
    async fn list_plugins(&self) -> Vec<PluginManifest> {
        self.plugins
            .read()
            .expect("plugin registry read lock")
            .values()
            .cloned()
            .collect()
    }

    async fn get_plugin(&self, plugin_id: &str) -> Option<PluginManifest> {
        self.plugins
            .read()
            .expect("plugin registry read lock")
            .get(plugin_id)
            .cloned()
    }

    async fn install_from_dir(&self, plugin_dir: &str) -> Result<PluginManifest, AppError> {
        if Path::new(plugin_dir).is_absolute() {
            return Err(AppError::PluginInstallFailed {
                plugin_dir: plugin_dir.to_string(),
                reason: "plugin_dir 必须为相对 plugin_root 的路径".to_string(),
            });
        }
        if Path::new(plugin_dir)
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(AppError::PluginInstallFailed {
                plugin_dir: plugin_dir.to_string(),
                reason: "plugin_dir 不允许包含 ..".to_string(),
            });
        }

        let dir = self.plugin_root.join(plugin_dir);
        let manifest_path = dir.join("plugin.json");
        let bytes = fs::read(&manifest_path).map_err(|e| AppError::PluginInstallFailed {
            plugin_dir: plugin_dir.to_string(),
            reason: format!("读取 plugin.json 失败 {}: {e}", manifest_path.display()),
        })?;
        let plugin: PluginManifest =
            serde_json::from_slice(&bytes).map_err(|e| AppError::PluginInstallFailed {
                plugin_dir: plugin_dir.to_string(),
                reason: format!("解析 plugin.json 失败: {e}"),
            })?;

        if plugin.id.trim().is_empty() {
            return Err(AppError::PluginInstallFailed {
                plugin_dir: plugin_dir.to_string(),
                reason: "plugin.id 不能为空".to_string(),
            });
        }

        self.plugins
            .write()
            .expect("plugin registry write lock")
            .insert(plugin.id.clone(), plugin.clone());
        Ok(plugin)
    }

    async fn uninstall(&self, plugin_id: &str) -> Result<(), AppError> {
        let removed = self
            .plugins
            .write()
            .expect("plugin registry write lock")
            .remove(plugin_id);
        if removed.is_none() {
            return Err(AppError::PluginNotFound(plugin_id.to_string()));
        }
        Ok(())
    }
}

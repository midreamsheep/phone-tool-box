use std::sync::Arc;

use crate::{domain::PluginManifest, ports::PluginRegistryPort};

use super::models::{HomePageItem, HomePaginationMeta, HomeResponse};

/// 主页聚合用例服务：将插件声明转换为前端分页入口。
pub(crate) struct HomeUseCases {
    registry: Arc<dyn PluginRegistryPort>,
}

impl HomeUseCases {
    pub(crate) fn new(registry: Arc<dyn PluginRegistryPort>) -> Self {
        Self { registry }
    }

    /// 主页聚合接口：
    /// - 将所有插件可展示页面合并成平铺列表；
    /// - 输出顺序固定为 plugin_id 升序；插件内页面按 order 升序；
    /// - 返回分页切片与元信息。
    pub(crate) async fn home(&self, page: u32, page_size: u32) -> HomeResponse {
        let items = self.build_home_page_items(self.registry.list_plugins().await);

        let total = items.len() as u32;
        let page_size = page_size.clamp(1, 50);
        let total_pages = if total == 0 {
            0
        } else {
            total.div_ceil(page_size)
        };
        let page = page.max(1);
        let current_page = if total_pages == 0 {
            1
        } else {
            page.min(total_pages)
        };

        let start = ((current_page - 1) * page_size) as usize;
        let end = (start + page_size as usize).min(items.len());
        let pages = if start < end {
            items[start..end].to_vec()
        } else {
            Vec::new()
        };

        HomeResponse {
            app_entry: "/app".to_string(),
            pages,
            meta: HomePaginationMeta {
                page: current_page,
                page_size,
                total,
                total_pages,
                has_prev: current_page > 1 && total_pages > 0,
                has_next: total_pages > 0 && current_page < total_pages,
            },
        }
    }

    fn build_home_page_items(&self, plugins: Vec<PluginManifest>) -> Vec<HomePageItem> {
        let mut plugins = plugins;
        // 注册表当前用 HashMap 存储，这里统一排序确保主页输出稳定可预测。
        plugins.sort_by(|a, b| a.id.cmp(&b.id));

        let mut items = Vec::new();
        for plugin in plugins {
            if plugin.frontend.pages.is_empty() {
                // 兼容旧 manifest：未声明 pages 时退化为“单页插件”。
                let default_route = plugin
                    .frontend
                    .route
                    .clone()
                    .unwrap_or_else(|| format!("/plugins/{}", plugin.id));
                items.push(HomePageItem {
                    page_id: format!("{}.main", plugin.id),
                    plugin_id: plugin.id.clone(),
                    plugin_name: plugin.name.clone(),
                    title: plugin.name.clone(),
                    route: default_route,
                    description: None,
                });
                continue;
            }

            let mut plugin_pages = plugin.frontend.pages.clone();
            plugin_pages.sort_by(|a, b| a.order.cmp(&b.order).then(a.id.cmp(&b.id)));

            for page in plugin_pages {
                let fallback_route = plugin
                    .frontend
                    .route
                    .clone()
                    .unwrap_or_else(|| format!("/plugins/{}/{}", plugin.id, page.id));
                let route = page.route.unwrap_or(fallback_route);
                items.push(HomePageItem {
                    page_id: format!("{}.{}", plugin.id, page.id),
                    plugin_id: plugin.id.clone(),
                    plugin_name: plugin.name.clone(),
                    title: if page.title.is_empty() {
                        plugin.name.clone()
                    } else {
                        page.title
                    },
                    route,
                    description: page.description,
                });
            }
        }
        items
    }
}

use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("配对请求不存在: {0}")]
    PairNotFound(String),
    #[error("配对码错误")]
    PairCodeInvalid,
    #[error("配对码已过期")]
    PairExpired,
    #[error("本机拒绝了本次配对请求")]
    PairRejected,
    #[error("会话无效")]
    SessionInvalid,
    #[error("会话已过期")]
    SessionExpired,
    #[error("已绑定客户端冲突: bound={bound_client}, request={request_client}")]
    SessionBoundConflict {
        bound_client: String,
        request_client: String,
    },
    #[error("插件不存在: {0}")]
    PluginNotFound(String),
    #[error("插件已禁用: {0}")]
    PluginDisabled(String),
    #[error("插件权限不足: {plugin_id} 缺少 {permission}")]
    PluginPermissionDenied {
        plugin_id: String,
        permission: String,
    },
    #[error("插件安装失败: {plugin_dir}, {reason}")]
    PluginInstallFailed { plugin_dir: String, reason: String },
    #[error("插件动作未声明或不支持: {plugin_id}:{action}")]
    InvalidAction { plugin_id: String, action: String },
    #[error("宿主能力不可用: {capability}")]
    CapabilityNotAvailable { capability: String },
    #[error("插件无权调用宿主能力: {plugin_id}:{capability}")]
    CapabilityActionNotAllowed {
        plugin_id: String,
        capability: String,
    },
    #[error("快捷键冲突: {hotkey}")]
    HotkeyConflict { hotkey: String },
    #[error("非法快捷键格式: {hotkey}")]
    InvalidHotkey { hotkey: String },
    #[error("插件缺少可执行入口: {plugin_id}")]
    PluginExecutableMissing { plugin_id: String },
    #[error("插件执行失败: {plugin_id}, {reason}")]
    PluginExecutionFailed { plugin_id: String, reason: String },
    #[error("插件协议错误: {plugin_id}, {reason}")]
    PluginProtocolInvalid { plugin_id: String, reason: String },
    #[error("请求缺少字段: {0}")]
    MissingField(&'static str),
    #[error("内部错误: {0}")]
    Internal(String),
}

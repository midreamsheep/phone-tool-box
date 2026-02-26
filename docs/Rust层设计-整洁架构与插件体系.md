# Rust层设计-整洁架构与插件体系

- 文档版本：v1.0
- 创建日期：2026-02-22
- 适用范围：Windows 服务端（Rust）
- 关联文档：
  - `docs/产品需求文档（PRD）-旧手机工具箱.md`
  - `docs/技术设计文档-旧手机工具箱.md`
  - `docs/接口与插件规范-旧手机工具箱.md`

## 1. 设计目标
1. 使用整洁架构隔离业务规则与技术实现，降低后续扩展成本。
2. Rust 层仅统一提供宿主系统能力（快捷键）。
3. 插件支持本地目录加载，外部插件可独立扩展能力。
4. 满足 HTTP/HTTPS 可切换、安全鉴权、WebSocket 实时事件需求。

## 2. 架构原则（整洁架构）
1. 依赖方向只向内：外层依赖内层，内层不依赖外层。
2. `Domain` 不引用网络、数据库、框架或操作系统 API。
3. `Application` 通过 Port（Trait）定义能力，通过 UseCase 编排流程。
4. `Infrastructure/Adapters` 实现 Port，对接 Axum、Windows API、插件进程。

## 3. 推荐项目结构（Rust Workspace）
```text
phone-tool-box/
  Cargo.toml
  crates/
    server/                     # 程序入口（Frameworks & Drivers）
    domain/                     # 实体、值对象、领域规则
    application/                # 用例层（UseCase）
    ports/                      # 入站/出站端口（Trait）
    infrastructure/
      adapters/
        http/                   # REST + WS 适配器（Axum）
        auth/                   # token、配对、会话适配器
        plugin-host/            # 插件宿主与动作路由
        os-windows/             # Windows 系统能力适配器
        frontend-host/          # 前端静态资源与插件前端资源暴露
      config/                   # 配置加载
      observability/            # 日志、trace、审计
    plugin-sdk/                 # 外部插件 SDK（协议与工具）
```

## 4. 分层职责

### 4.1 Domain 层
1. 核心实体：
   - `Session`
   - `ClientBinding`
   - `PluginMeta`
   - `Permission`
   - `ClipboardRevision`
2. 领域规则：
   - 单客户端单服务端绑定规则。
   - 权限判定规则。
   - 剪贴板去重与回环保护规则（`source_id + revision`）。

### 4.2 Application 层
1. 关键用例：
   - `PairDeviceUseCase`
   - `RefreshSessionUseCase`
   - `ListPluginsUseCase`
   - `ExecutePluginActionUseCase`
   - `PublishEventUseCase`
2. 用例只依赖 Port，不依赖 Axum/Windows/文件系统。

### 4.3 Ports 层
1. 入站 Port：
   - `CommandBus`
   - `QueryBus`
2. 出站 Port（Trait）：
   - `SessionRepoPort`
   - `TokenServicePort`
   - `PluginRegistryPort`
   - `PluginExecutorPort`
   - `EventBusPort`
   - `SystemHotkeyPort`

### 4.4 Adapters + Infrastructure 层
1. HTTP/WS 适配器：请求解码 -> UseCase -> 响应编码。
2. Windows 适配器：调用 `windows` crate 执行系统能力。
3. Plugin Host 适配器：扫描目录、拉起插件进程、路由 action。
4. 配置与日志：文件配置、环境变量覆盖、结构化审计日志。

## 5. Rust 层能力提供机制
1. 前端插件只调用网关 API：`POST /api/plugins/{plugin_id}/action/{action}`。
2. `infrastructure/adapters/http` 将请求映射到 `ExecutePluginActionUseCase`。
3. 用例调用 `PluginExecutorPort`。
4. `infrastructure/adapters/plugin-host` 根据 `{plugin_id, action}` 找到插件执行器并调用。
5. 若 `action` 属于宿主能力（当前仅 `hotkey.*`），调用 `infrastructure/adapters/os-windows`。
6. 若是外部插件，走插件进程协议并回传结果。
7. 实时状态变化由插件或宿主统一通过 `EventBusPort` 推送到 WS。
8. 宿主能力发现接口：`GET /api/capabilities`。
9. 插件可通过 `host.call(capability, action, payload)` 访问宿主能力。
10. 当前 `/api/capabilities` 至少暴露 `hotkey.register`、`hotkey.unregister`。

### 5.1 混合能力模型
1. `host` 模式：插件动作优先走宿主能力。
2. `self` 模式：插件进程自实现能力，宿主仅负责调用和隔离。
3. `mixed` 模式：插件内部动作按需在 `host` 和 `self` 间分配。
4. 规则：
   - 快捷键能力必须走 `host`（统一注册与冲突仲裁）。
   - 剪贴板与音频能力默认走 `self`（由插件自行实现）。
   - 宿主未支持能力可走 `self`，并允许未来迁移到 `host`。

## 6. 前端向客户端暴露方案（Rust 承载）
1. 前端宿主构建产物（Vue `dist`）由 `infrastructure/adapters/frontend-host` 托管为静态资源。
2. 入口路由建议：
   - `GET /` 或 `GET /app`：返回宿主 `index.html`。
   - `GET /assets/*`：返回宿主静态资源。
3. 前端插件资源暴露建议：
   - `GET /plugins/{plugin_id}/ui/*`：返回插件前端资源文件。
4. 页面配置由 API 返回：
   - `GET /api/home`：返回导航、插件入口、前端路由映射。
5. 客户端访问方式：
   - Android 壳：连接成功后 WebView 加载 `http://{host}:{port}/app`（启用 TLS 时改为 `https`）。
   - 浏览器模式：直接访问 `http://{host}:{port}/app`（启用 TLS 时改为 `https`）。
6. 安全要求：
   - 默认通过 HTTP 访问；启用 TLS 后所有前端资源与 API 通过 HTTPS 访问。
   - 受保护页面在未鉴权时重定向到配对/连接页。
7. 缓存策略：
   - 资源文件名带 hash，长期缓存。
   - `index.html` 短缓存，保证插件入口更新可见。

## 7. 插件体系设计（Rust）

### 7.1 关键决策
1. 外部插件默认采用“独立进程插件”而非 Rust 动态库直连。
2. 原因：
   - Rust 动态库 ABI 不稳定，跨编译器版本风险高。
   - 进程隔离更安全，插件崩溃不拖垮主进程。
   - 权限控制和资源限制更容易实施。

### 7.2 插件目录
```text
plugins/
  media-control/
    plugin.json
    bin/
      windows-x86_64/
        plugin.exe
  text-push/
    plugin.json
    bin/windows-x86_64/plugin.exe
```

### 7.3 plugin.json（Rust 侧关注）
1. 基础信息：`id`、`name`、`version`。
2. 执行入口：`backend.entry`（可执行文件路径）。
3. 能力声明：`actions`、`permissions`。
4. 能力模式：`capability_mode`（`host|self|mixed`）。
5. 兼容信息：`api_compat`（插件协议兼容版本）。

### 7.4 生命周期
1. `discover`：扫描并解析 manifest。
2. `validate`：字段、权限、兼容版本校验。
3. `start`：拉起插件进程，执行握手。
4. `serve`：接收 action 调用与事件上报。
5. `stop`：优雅关闭；超时后强制终止。

### 7.5 插件通信协议（建议）
1. 传输：`stdin/stdout` 的 JSON Lines（每行一条 JSON）。
2. 请求：
```json
{"id":"r1","type":"call","action":"media.play_pause","payload":{}}
```
3. 响应：
```json
{"id":"r1","type":"result","ok":true,"payload":{"state":"playing"}}
```
4. 事件：
```json
{"type":"event","event":"media.state_changed","payload":{"state":"paused"}}
```

### 7.6 错误与超时
1. 插件 action 默认超时 1500ms（可按动作配置）。
2. 超时或进程异常时返回统一错误码：
   - `PLUGIN_TIMEOUT`
   - `PLUGIN_CRASHED`
   - `PLUGIN_PERMISSION_DENIED`
3. 异常插件熔断后进入 `degraded` 状态，避免持续拖慢主服务。

## 8. 外部依赖（建议）

### 8.1 核心运行时与网络
1. `tokio`：异步运行时。
2. `axum`：HTTP/WS 框架。
3. `tower`、`tower-http`：中间件（CORS、trace、限流等）。
4. `axum-server` + `rustls`：可选 HTTPS 证书与 TLS 服务。
5. `serde`、`serde_json`：序列化协议。

### 8.2 安全与会话
1. `jsonwebtoken`：token 签发与校验。
2. `uuid`：会话与 trace 标识。
3. `sha2`：摘要（如剪贴板内容 hash）。
4. `rand`：配对码、随机 token 片段。

### 8.3 可观测性与错误处理
1. `tracing`、`tracing-subscriber`：日志与 tracing。
2. `thiserror`：领域/应用层错误类型。
3. `anyhow`：边界层聚合错误。

### 8.4 配置与数据
1. `config` 或 `figment`：配置文件 + 环境变量覆盖。
2. `toml`：配置解析。
3. `dashmap`：并发状态缓存（会话、插件状态）。

### 8.5 Windows 能力
1. `windows`：调用 Win32（快捷键注册、键盘钩子相关能力）。
2. 剪贴板与音频相关依赖由插件侧自行选择（不在宿主依赖清单强制要求）。

### 8.6 插件宿主
1. `tokio::process`：插件进程生命周期管理。
2. `schemars`：manifest JSON Schema 校验（可选）。

## 9. 关键 Trait 设计（示例）
```rust
pub trait PluginExecutorPort: Send + Sync {
    async fn call(
        &self,
        plugin_id: &str,
        action: &str,
        payload: serde_json::Value,
        ctx: CallContext,
    ) -> Result<serde_json::Value, PluginError>;
}

pub trait EventBusPort: Send + Sync {
    async fn publish(&self, msg: EventEnvelope) -> Result<(), EventBusError>;
}
```

## 10. 请求到系统能力的调用链
1. HTTP `POST /api/plugins/{plugin_id}/action/{action}`。
2. 认证中间件校验 token 与绑定关系。
3. UseCase 校验插件权限、参数、会话状态。
4. 根据 `capability_mode` 决定走宿主执行器或插件执行器。
5. 若宿主能力不可用，返回 `CAPABILITY_NOT_AVAILABLE`，并允许插件回退到 `self` 路径。
6. 插件执行后返回结果；必要时发布 WS 事件。
7. 统一响应模型返回前端。

## 11. 配置建议
```toml
[server]
host = "0.0.0.0"
port = 8443
tls_cert = "certs/server.crt"
tls_key = "certs/server.key"

[plugin]
root = "plugins"
default_timeout_ms = 1500
max_restarts = 3

[frontend]
app_entry = "/app"
dist_dir = "web/dist"
plugin_ui_mount = "/plugins"

[security]
token_ttl_sec = 3600
pair_code_ttl_sec = 120
```

## 12. 测试策略（Rust）
1. Domain 单测：绑定规则、权限规则、剪贴板去重规则。
2. UseCase 单测：通过 mock Port 测流程与错误分支。
3. Adapter 集成测：HTTP 路由、插件进程通信、WS 广播。
4. 合约测试：`plugin-sdk` 与宿主协议兼容性。
5. 稳定性测试：插件崩溃恢复、超时熔断、重连顺序。

## 13. 实施顺序建议
1. 先搭建 `domain + application + ports`（不接具体框架）。
2. 再接 `infrastructure/adapters/http` 和 `infrastructure/adapters/auth` 跑通连接流程。
3. 再实现 `infrastructure/adapters/os-windows` 的内置插件能力。
4. 再实现 `infrastructure/adapters/frontend-host` 暴露宿主与插件前端资源。
5. 最后引入 `infrastructure/adapters/plugin-host` 与 `plugin-sdk` 支持外部插件。

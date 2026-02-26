# 端到端联调指南-快捷键与WS

- 创建日期：2026-02-22
- 目的：验证“宿主快捷键 + 插件 self 执行器 + WS 事件推送”完整链路。

## 1. 预备条件
1. 使用 Windows（验证真实 `RegisterHotKey`）。
2. 已安装 Rust 工具链。
3. 当前仓库根目录包含：
   - `plugins/hotkey-control/plugin.json`
   - `plugins/clipboard-sync/plugin.json`
   - `plugins/volume-control/plugin.json`

## 2. 构建并启动
1. 构建主程序与示例插件：
```bash
cargo build
```
2. 启动服务端：
```bash
cargo run
```
3. 默认监听地址：
   - `http://0.0.0.0:8443`（当前实现为 HTTP；后续接入 HTTPS 证书配置）
4. 可选环境变量：
   - `PTB_ENABLE_DEBUG_ROUTES=true`：开启 `/debug/ws` 与 `/api/debug/events/publish`
   - `PTB_PLUGIN_EXEC_MODE=persistent|oneshot`：self 执行器模式（默认 `persistent`）
   - `PTB_PLUGIN_EXEC_TIMEOUT_MS=1500`：插件执行超时毫秒
   - `PTB_TLS_CERT=/path/server.crt` + `PTB_TLS_KEY=/path/server.key`：开启 HTTPS

## 3. 基础接口检查
1. 查询宿主能力：
```bash
curl http://127.0.0.1:8443/api/capabilities
```
预期：只包含 `hotkey` 能力。

2. 查询插件：
```bash
curl http://127.0.0.1:8443/api/plugins
```

## 4. WS 事件订阅
1. 使用 `wscat`（或任意 WS 客户端）：
```bash
wscat -c ws://127.0.0.1:8443/api/ws
```
2. 保持连接，等待后续动作触发事件。
3. 也可打开浏览器调试页（需开启调试路由）：
```text
http://127.0.0.1:8443/debug/ws
```

## 5. 快捷键链路验证（宿主能力）
1. 注册快捷键：
```bash
curl -X POST http://127.0.0.1:8443/api/plugins/hotkey-control/action/hotkey.register \
  -H "content-type: application/json" \
  -d "{\"payload\":{\"hotkey\":\"Ctrl+Shift+K\"}}"
```
2. 预期：
   - HTTP 返回 `execution_mode = host`
   - WS 收到 `hotkey.registered`
3. 在 Windows 上按下 `Ctrl+Shift+K`：
   - WS 预期收到 `hotkey.triggered`
4. 注销快捷键：
```bash
curl -X POST http://127.0.0.1:8443/api/plugins/hotkey-control/action/hotkey.unregister \
  -H "content-type: application/json" \
  -d "{\"payload\":{\"hotkey\":\"Ctrl+Shift+K\"}}"
```
5. 预期 WS 收到 `hotkey.unregistered`。

## 6. self 执行器链路验证（插件进程协议）
1. 调用音量插件动作：
```bash
curl -X POST http://127.0.0.1:8443/api/plugins/volume-control/action/audio.set_volume \
  -H "content-type: application/json" \
  -d "{\"payload\":{\"value\":55}}"
```
2. 预期：
   - HTTP 返回 `execution_mode = self`
   - 返回体 `payload` 中含 `echo_payload`

## 7. 常见问题
1. `PLUGIN_EXECUTABLE_MISSING`：
   - 说明 `plugin.json` 的 `backend.entry` 路径不存在。
2. `PLUGIN_PROTOCOL_INVALID`：
   - 说明插件返回内容不符合 JSON Lines 协议。
3. `HOTKEY_CONFLICT`：
   - 说明快捷键已被系统或其他插件占用。
4. `404` 访问 `/debug/ws`：
   - 说明未设置 `PTB_ENABLE_DEBUG_ROUTES=true`。

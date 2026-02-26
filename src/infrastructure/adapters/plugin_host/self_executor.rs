use std::{collections::HashMap, time::Duration};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{Mutex, mpsc, oneshot},
    time::timeout,
};

use crate::{
    domain::{AppError, PluginManifest},
    ports::PluginSelfExecutorPort,
};

/// 插件 self 执行器：
/// - `persistent=false`：单次调用拉起进程（一次请求一次进程）；
/// - `persistent=true`：按插件维度复用常驻进程（请求串行进队）。
pub struct ProcessSelfExecutor {
    timeout: Duration,
    persistent: bool,
    workers: Mutex<HashMap<String, WorkerHandle>>,
}

impl ProcessSelfExecutor {
    pub fn new(timeout_ms: u64, persistent: bool) -> Self {
        Self {
            timeout: Duration::from_millis(timeout_ms),
            persistent,
            workers: Mutex::new(HashMap::new()),
        }
    }

    async fn execute_oneshot(
        &self,
        plugin: &PluginManifest,
        action: &str,
        payload: Value,
    ) -> Result<Value, AppError> {
        let entry =
            plugin
                .backend
                .entry
                .as_deref()
                .ok_or_else(|| AppError::PluginExecutableMissing {
                    plugin_id: plugin.id.clone(),
                })?;

        let mut process = spawn_process(&plugin.id, entry).await?;
        let result = call_process(
            &plugin.id,
            &mut process,
            "req-oneshot",
            action,
            payload,
            self.timeout,
        )
        .await;
        if result.is_err() {
            let _ = process.child.kill().await;
        }
        // 单次模式下主动回收子进程，避免僵尸进程残留。
        let _ = timeout(Duration::from_millis(200), process.child.wait()).await;
        result
    }

    async fn execute_persistent(
        &self,
        plugin: &PluginManifest,
        action: &str,
        payload: Value,
    ) -> Result<Value, AppError> {
        let entry =
            plugin
                .backend
                .entry
                .as_deref()
                .ok_or_else(|| AppError::PluginExecutableMissing {
                    plugin_id: plugin.id.clone(),
                })?;

        let mut last_send_err: Option<String> = None;
        for attempt in 0..2 {
            let handle = self.ensure_worker(&plugin.id, entry).await?;
            let (resp_tx, resp_rx) = oneshot::channel();
            match handle
                .tx
                .send(WorkerRequest {
                    action: action.to_string(),
                    payload: payload.clone(),
                    response: resp_tx,
                })
                .await
            {
                Ok(()) => {
                    return resp_rx
                        .await
                        .map_err(|e| AppError::Internal(format!("worker response failed: {e}")))?;
                }
                Err(e) => {
                    last_send_err = Some(e.to_string());
                    // worker 失效时移除句柄并重试一次，允许自动重建。
                    let mut workers = self.workers.lock().await;
                    workers.remove(&plugin.id);
                    drop(workers);
                    if attempt == 1 {
                        break;
                    }
                }
            }
        }
        Err(AppError::Internal(format!(
            "worker send failed: {}",
            last_send_err.unwrap_or_else(|| "unknown".to_string())
        )))
    }

    async fn ensure_worker(&self, plugin_id: &str, entry: &str) -> Result<WorkerHandle, AppError> {
        let mut workers = self.workers.lock().await;
        if let Some(handle) = workers.get(plugin_id) {
            return Ok(handle.clone());
        }

        let handle = WorkerHandle::spawn(plugin_id.to_string(), entry.to_string(), self.timeout);
        workers.insert(plugin_id.to_string(), handle.clone());
        Ok(handle)
    }
}

impl Default for ProcessSelfExecutor {
    fn default() -> Self {
        Self::new(1500, false)
    }
}

#[async_trait]
impl PluginSelfExecutorPort for ProcessSelfExecutor {
    async fn execute(
        &self,
        plugin: &PluginManifest,
        action: &str,
        payload: Value,
    ) -> Result<Value, AppError> {
        if !plugin.supports_action(action) {
            return Err(AppError::InvalidAction {
                plugin_id: plugin.id.clone(),
                action: action.to_string(),
            });
        }

        if self.persistent {
            self.execute_persistent(plugin, action, payload).await
        } else {
            self.execute_oneshot(plugin, action, payload).await
        }
    }
}

#[derive(Debug, Serialize)]
struct PluginCallRequest {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    action: String,
    payload: Value,
}

#[derive(Debug, Deserialize)]
struct PluginCallResponse {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    ok: bool,
    payload: Option<Value>,
    error: Option<String>,
}

struct PluginProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: Lines<BufReader<ChildStdout>>,
}

async fn spawn_process(plugin_id: &str, entry: &str) -> Result<PluginProcess, AppError> {
    let mut child = Command::new(entry)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| AppError::PluginExecutionFailed {
            plugin_id: plugin_id.to_string(),
            reason: format!("启动失败: {e}"),
        })?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| AppError::PluginExecutionFailed {
            plugin_id: plugin_id.to_string(),
            reason: "stdin 不可用".to_string(),
        })?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::PluginExecutionFailed {
            plugin_id: plugin_id.to_string(),
            reason: "stdout 不可用".to_string(),
        })?;

    Ok(PluginProcess {
        child,
        stdin,
        stdout: BufReader::new(stdout).lines(),
    })
}

async fn call_process(
    plugin_id: &str,
    process: &mut PluginProcess,
    req_id: &str,
    action: &str,
    payload: Value,
    timeout_dur: Duration,
) -> Result<Value, AppError> {
    let request = PluginCallRequest {
        id: req_id.to_string(),
        kind: "call".to_string(),
        action: action.to_string(),
        payload,
    };

    let request_line =
        serde_json::to_string(&request).map_err(|e| AppError::PluginProtocolInvalid {
            plugin_id: plugin_id.to_string(),
            reason: format!("请求序列化失败: {e}"),
        })? + "\n";

    process
        .stdin
        .write_all(request_line.as_bytes())
        .await
        .map_err(|e| AppError::PluginExecutionFailed {
            plugin_id: plugin_id.to_string(),
            reason: format!("写入请求失败: {e}"),
        })?;
    process
        .stdin
        .flush()
        .await
        .map_err(|e| AppError::PluginExecutionFailed {
            plugin_id: plugin_id.to_string(),
            reason: format!("刷新请求失败: {e}"),
        })?;

    let line = timeout(timeout_dur, process.stdout.next_line())
        .await
        .map_err(|_| AppError::PluginExecutionFailed {
            plugin_id: plugin_id.to_string(),
            reason: "插件响应超时".to_string(),
        })?
        .map_err(|e| AppError::PluginExecutionFailed {
            plugin_id: plugin_id.to_string(),
            reason: format!("读取响应失败: {e}"),
        })?
        .ok_or_else(|| AppError::PluginProtocolInvalid {
            plugin_id: plugin_id.to_string(),
            reason: "插件未返回任何响应".to_string(),
        })?;

    let response: PluginCallResponse =
        serde_json::from_str(&line).map_err(|e| AppError::PluginProtocolInvalid {
            plugin_id: plugin_id.to_string(),
            reason: format!("响应反序列化失败: {e}"),
        })?;

    if response.kind != "result" || response.id != req_id {
        return Err(AppError::PluginProtocolInvalid {
            plugin_id: plugin_id.to_string(),
            reason: "响应类型或请求 id 不匹配".to_string(),
        });
    }

    if response.ok {
        Ok(response.payload.unwrap_or_else(|| json!({})))
    } else {
        Err(AppError::PluginExecutionFailed {
            plugin_id: plugin_id.to_string(),
            reason: response.error.unwrap_or_else(|| "插件返回失败".to_string()),
        })
    }
}

#[derive(Clone)]
struct WorkerHandle {
    tx: mpsc::Sender<WorkerRequest>,
}

struct WorkerRequest {
    action: String,
    payload: Value,
    response: oneshot::Sender<Result<Value, AppError>>,
}

impl WorkerHandle {
    fn spawn(plugin_id: String, entry: String, timeout_dur: Duration) -> Self {
        let (tx, mut rx) = mpsc::channel::<WorkerRequest>(64);
        tokio::spawn(async move {
            let mut process: Option<PluginProcess> = None;
            let mut seq = 0u64;

            while let Some(req) = rx.recv().await {
                if process.is_none() {
                    match spawn_process(&plugin_id, &entry).await {
                        Ok(p) => process = Some(p),
                        Err(e) => {
                            let _ = req.response.send(Err(e));
                            continue;
                        }
                    }
                }

                seq += 1;
                let req_id = format!("req-{seq}");
                let result = call_process(
                    &plugin_id,
                    process.as_mut().expect("worker process exists"),
                    &req_id,
                    &req.action,
                    req.payload,
                    timeout_dur,
                )
                .await;

                if result.is_err() {
                    // 进程异常时清空实例，下次请求自动重建。
                    if let Some(mut p) = process.take() {
                        let _ = p.child.kill().await;
                    }
                }
                let _ = req.response.send(result);
            }

            if let Some(mut p) = process {
                let _ = p.child.kill().await;
                let _ = timeout(Duration::from_millis(200), p.child.wait()).await;
            }
        });
        Self { tx }
    }
}

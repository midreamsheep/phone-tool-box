use async_trait::async_trait;

use crate::{domain::AppError, ports::PairApprovalPort};

/// 默认配对确认适配器。
///
/// 行为：
/// - Windows：弹出系统确认框；
/// - 非 Windows：默认放行（便于开发与测试）。
#[derive(Default)]
pub struct DefaultPairApproval;

#[async_trait]
impl PairApprovalPort for DefaultPairApproval {
    async fn request_pair_approval(&self, client_id: &str) -> Result<(), AppError> {
        #[cfg(target_os = "windows")]
        {
            let client_id_owned = client_id.to_string();
            let approved = tokio::task::spawn_blocking(move || {
                use windows::Win32::UI::WindowsAndMessaging::{
                    IDYES, MB_ICONQUESTION, MB_SYSTEMMODAL, MB_YESNO, MessageBoxW,
                };
                use windows::core::HSTRING;

                let text = HSTRING::from(format!(
                    "客户端 {client_id_owned} 正在申请连接 Phone Tool Box，是否允许？"
                ));
                let title = HSTRING::from("Phone Tool Box 配对确认");
                let decision = unsafe {
                    MessageBoxW(
                        None,
                        &text,
                        &title,
                        MB_YESNO | MB_ICONQUESTION | MB_SYSTEMMODAL,
                    )
                };
                decision == IDYES
            })
            .await
            .map_err(|e| AppError::Internal(format!("等待本机配对确认失败: {e}")))?;

            if approved {
                return Ok(());
            }
            return Err(AppError::PairRejected);
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = client_id;
            Ok(())
        }
    }
}

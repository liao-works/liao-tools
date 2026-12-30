use crate::commands::revcal::batch::{run_batch_cancellable, BatchConfig};
use crate::commands::revcal::excel::{read_codes, write_results};
use crate::models::revcal::{RevCalBatchResult, RevCalProduct, RevCalQueryResult};
use crate::AppState;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{Emitter, Manager};

/// 单码查询（支持 ASIN/UPC/EAN/ISBN/标题关键词）
#[tauri::command]
pub async fn revcal_search(
    keywords: String,
    country_code: String,
    app_handle: tauri::AppHandle,
) -> Result<Vec<RevCalProduct>, String> {
    let keywords = keywords.trim().to_string();
    if keywords.is_empty() {
        return Err("查询内容不能为空".to_string());
    }
    let client = app_handle.state::<AppState>().revcal_client.clone();
    client.search(&keywords, &country_code).await.map_err(|e| e.to_string())
}

/// 批量查询：逐码顺序请求（约 0.8s/次 + 抖动），进度通过 revcal-batch-progress 事件上报；
/// 遇到上游限流或暂停时保留剩余编码。
#[tauri::command]
pub async fn revcal_batch_search(
    codes: Vec<String>,
    country_code: String,
    app_handle: tauri::AppHandle,
    window: tauri::Window,
    use_apify: Option<bool>,
    apify_slot: Option<u8>,
) -> Result<RevCalBatchResult, String> {
    if apify_slot.is_some() || use_apify.unwrap_or(false) {
        return super::apify::search(codes, &country_code, apify_slot).await;
    }
    let state = app_handle.state::<AppState>();
    let client = state.revcal_client.clone();
    let cancel_flag = state.revcal_cancel.clone();
    let cancel_notify = state.revcal_cancel_notify.clone();
    cancel_flag.store(false, Ordering::SeqCst);

    let result = run_batch_cancellable(
        codes,
        country_code,
        |code: String, cc: String| {
            let client = client.clone();
            async move { client.search(&code, &cc).await }
        },
        BatchConfig {
            request_delay: Duration::from_millis(800),
        },
        |current, total, code, status| {
            let _ = window.emit(
                "revcal-batch-progress",
                serde_json::json!({
                    "current": current,
                    "total": total,
                    "code": code,
                    "status": status
                }),
            );
        },
        Some((cancel_flag, cancel_notify)),
    )
    .await;
    Ok(result)
}

/// 通知正在运行的 revcal 批量查询尽快停止并保留已完成结果
#[tauri::command]
pub fn revcal_cancel_batch(app_handle: tauri::AppHandle) {
    let state = app_handle.state::<AppState>();
    state.revcal_cancel.store(true, Ordering::SeqCst);
    state.revcal_cancel_notify.notify_waiters();
}

/// 从 Excel 第一列读取查询码（跳过表头，过滤空白行）
#[tauri::command]
pub async fn revcal_read_excel_codes(input_path: String) -> Result<Vec<String>, String> {
    read_codes(&input_path).map_err(|e| e.to_string())
}

/// 将查询结果导出为 Excel 文件（split_dimensions=true 时尺寸拆分为长/宽/高/重量数值列）
#[tauri::command]
pub async fn revcal_export_excel(
    results: Vec<RevCalQueryResult>,
    output_path: String,
    split_dimensions: bool,
) -> Result<String, String> {
    if results.is_empty() {
        return Err("没有可导出的查询结果".to_string());
    }
    write_results(&output_path, &results, split_dimensions).map_err(|e| e.to_string())?;
    Ok(output_path)
}

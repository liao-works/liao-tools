//! 物流追踪内嵌浏览视图（Tauri 2.0 child WebView2）。
//! 直接在「物流追踪」页面区域内显示 17TRACK / 船司官网 / 5688 页面，
//! 无需跳转外部浏览器；由前端按视口坐标与浮层状态同步位置和可见性。

use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{Emitter, LogicalPosition, LogicalSize, Manager, Rect, Url, WebviewUrl};

const EMBED_LABEL: &str = "tracking-embed";

pub(crate) fn validate_http_url(raw: &str) -> Result<Url, String> {
    let parsed = Url::parse(raw.trim()).map_err(|e| format!("无效网址：{e}"))?;
    match parsed.scheme() {
        "http" | "https" => Ok(parsed),
        other => Err(format!("不支持的协议：{other}")),
    }
}

pub(crate) fn clamp_bounds(x: f64, y: f64, width: f64, height: f64) -> (f64, f64, f64, f64) {
    let cx = if x.is_finite() { x.max(0.0) } else { 0.0 };
    let cy = if y.is_finite() { y.max(0.0) } else { 0.0 };
    let cw = if width.is_finite() { width.max(1.0) } else { 1.0 };
    let ch = if height.is_finite() { height.max(1.0) } else { 1.0 };
    (cx, cy, cw, ch)
}

fn make_rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    let (cx, cy, cw, ch) = clamp_bounds(x, y, width, height);
    Rect {
        position: LogicalPosition::new(cx, cy).into(),
        size: LogicalSize::new(cw, ch).into(),
    }
}

/// 打开或跳转内嵌追踪视图
#[tauri::command]
pub fn tracking_embed_open(
    url: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let parsed_url = validate_http_url(&url)?;
    let (cx, cy, cw, ch) = clamp_bounds(x, y, width, height);

    if let Some(wv) = app_handle.get_webview(EMBED_LABEL) {
        let _ = wv.set_bounds(make_rect(cx, cy, cw, ch));
        let _ = wv.show();
        wv.navigate(parsed_url).map_err(|e| format!("跳转失败：{e}"))?;
        return Ok(());
    }

    let window = app_handle
        .get_window("main")
        .ok_or_else(|| "未找到主窗口".to_string())?;

    let app_for_load = app_handle.clone();
    let app_for_new = app_handle.clone();

    let builder = WebviewBuilder::new(EMBED_LABEL, WebviewUrl::External(parsed_url))
        .on_page_load(move |_wv, payload| {
            let loading = matches!(payload.event(), PageLoadEvent::Started);
            let _ = app_for_load.emit(
                "tracking-embed-state",
                serde_json::json!({
                    "loading": loading,
                    "url": payload.url().as_str(),
                }),
            );
        })
        .on_new_window(move |target_url, _features| {
            if matches!(target_url.scheme(), "http" | "https") {
                if let Some(wv) = app_for_new.get_webview(EMBED_LABEL) {
                    let _ = wv.navigate(target_url);
                }
            }
            NewWindowResponse::Deny
        });

    window
        .add_child(
            builder,
            LogicalPosition::new(cx, cy),
            LogicalSize::new(cw, ch),
        )
        .map_err(|e| format!("创建内嵌浏览视图失败：{e}"))?;

    Ok(())
}

/// 同步内嵌浏览视图位置和尺寸
#[tauri::command]
pub fn tracking_embed_set_bounds(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    if let Some(wv) = app_handle.get_webview(EMBED_LABEL) {
        wv.set_bounds(make_rect(x, y, width, height))
            .map_err(|e| format!("调整内嵌视图位置失败：{e}"))?;
    }
    Ok(())
}

/// 显示或隐藏内嵌浏览视图（浮层或切页时隐藏，避免原生 HWND 遮挡）
#[tauri::command]
pub fn tracking_embed_set_visible(
    visible: bool,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    if let Some(wv) = app_handle.get_webview(EMBED_LABEL) {
        if visible {
            wv.show().map_err(|e| format!("显示内嵌视图失败：{e}"))?;
        } else {
            wv.hide().map_err(|e| format!("隐藏内嵌视图失败：{e}"))?;
        }
    }
    Ok(())
}

/// 刷新内嵌浏览视图
#[tauri::command]
pub fn tracking_embed_reload(app_handle: tauri::AppHandle) -> Result<(), String> {
    if let Some(wv) = app_handle.get_webview(EMBED_LABEL) {
        wv.reload().map_err(|e| format!("刷新内嵌视图失败：{e}"))?;
    }
    Ok(())
}

/// 内嵌浏览视图后退一页
#[tauri::command]
pub fn tracking_embed_back(app_handle: tauri::AppHandle) -> Result<(), String> {
    if let Some(wv) = app_handle.get_webview(EMBED_LABEL) {
        wv.eval("window.history.back()")
            .map_err(|e| format!("后退失败：{e}"))?;
    }
    Ok(())
}

/// 关闭并销毁内嵌浏览视图
#[tauri::command]
pub fn tracking_embed_close(app_handle: tauri::AppHandle) -> Result<(), String> {
    if let Some(wv) = app_handle.get_webview(EMBED_LABEL) {
        wv.close().map_err(|e| format!("关闭内嵌视图失败：{e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_http_url_allows_http_and_https_only() {
        assert!(validate_http_url("https://t.17track.net/zh-cn#nums=SHZ8837251E").is_ok());
        assert!(validate_http_url("http://www.evergreen-marine.com/").is_ok());
        assert!(validate_http_url("javascript:alert(1)").is_err());
        assert!(validate_http_url("file:///etc/passwd").is_err());
        assert!(validate_http_url("not a url").is_err());
    }

    #[test]
    fn clamp_bounds_enforces_safe_dimensions() {
        assert_eq!(clamp_bounds(-20.0, -5.0, 0.0, -10.0), (0.0, 0.0, 1.0, 1.0));
        assert_eq!(
            clamp_bounds(f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::NAN),
            (0.0, 0.0, 1.0, 1.0)
        );
        assert_eq!(clamp_bounds(120.5, 80.0, 900.0, 500.0), (120.5, 80.0, 900.0, 500.0));
    }
}

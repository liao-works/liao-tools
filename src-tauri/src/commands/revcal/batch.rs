use crate::models::revcal::{FetchError, RevCalBatchResult, RevCalProduct, RevCalQueryResult};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

/// 批量查询配置
pub struct BatchConfig {
    /// 相邻请求之间的基础间隔（实际间隔附加 0~400ms 随机抖动，降低触发限流风险）
    pub request_delay: Duration,
}

/// 服务暂停时保留已完成结果，其余编码留待手动补查。
pub async fn run_batch<F, Fut>(
    codes: Vec<String>,
    country_code: String,
    fetch: F,
    config: BatchConfig,
    on_progress: impl FnMut(usize, usize, &str, &str),
) -> RevCalBatchResult
where
    F: FnMut(String, String) -> Fut,
    Fut: Future<Output = Result<Vec<RevCalProduct>, FetchError>>,
{
    run_batch_cancellable(codes, country_code, fetch, config, on_progress, None).await
}

/// 可取消的批量查询：取消时保留已完成结果并标记 `cancelled = true`。
pub async fn run_batch_cancellable<F, Fut>(
    codes: Vec<String>,
    country_code: String,
    mut fetch: F,
    config: BatchConfig,
    mut on_progress: impl FnMut(usize, usize, &str, &str),
    cancel: Option<(Arc<AtomicBool>, Arc<Notify>)>,
) -> RevCalBatchResult
where
    F: FnMut(String, String) -> Fut,
    Fut: Future<Output = Result<Vec<RevCalProduct>, FetchError>>,
{
    let codes: Vec<String> = codes
        .into_iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();
    let total = codes.len();
    let mut results = Vec::with_capacity(total);
    let mut was_cancelled = false;

    let is_cancelled = || {
        cancel
            .as_ref()
            .is_some_and(|(flag, _)| flag.load(Ordering::Relaxed))
    };

    // 首趟
    for (index, code) in codes.iter().enumerate() {
        if is_cancelled() {
            was_cancelled = true;
            break;
        }
        let outcome = fetch(code.clone(), country_code.clone()).await;
        let paused = matches!(outcome, Err(FetchError::Paused(_)));
        let (products, error, status) = match outcome {
            Ok(products) => (products, None, "success"),
            Err(e) => (Vec::new(), Some(e.to_string()), "error"),
        };
        on_progress(index + 1, total, code, status);
        results.push(RevCalQueryResult {
            code: code.clone(),
            products,
            error,
        });
        if paused {
            results.extend(codes[index + 1..].iter().map(|code| RevCalQueryResult {
                code: code.clone(),
                products: Vec::new(),
                error: Some("未查询：接口暂停，请稍后补查".into()),
            }));
            break;
        }
        if index + 1 < total {
            let delay = config.request_delay + Duration::from_millis(jitter_millis());
            if let Some((flag, notify)) = &cancel {
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    _ = notify.notified() => {
                        if flag.load(Ordering::Relaxed) {
                            was_cancelled = true;
                            break;
                        }
                    }
                }
            } else {
                tokio::time::sleep(delay).await;
            }
        }
    }

    let completed_total = results.len();
    let success = results.iter().filter(|r| r.error.is_none()).count();
    RevCalBatchResult {
        total: completed_total,
        success,
        failed: completed_total - success,
        cancelled: was_cancelled,
        results,
    }
}

fn jitter_millis() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    nanos % 400
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::revcal::RevCalProduct;

    fn product(asin: &str) -> RevCalProduct {
        RevCalProduct {
            asin: asin.to_string(),
            title: format!("商品 {}", asin),
            brand: None,
            image_url: None,
            product_link: None,
            length: None,
            width: None,
            height: None,
            dimension_unit: None,
            weight: None,
            weight_unit: None,
            price: None,
            currency: None,
            fee_category: None,
            sales_rank: None,
            sales_rank_context: None,
            reviews_count: None,
            rating: None,
            offer_count: None,
            dimensions_official: String::new(),
        }
    }

    #[tokio::test]
    async fn batch_collects_results_in_order_with_progress() {
        let codes = vec!["B1".to_string(), "B2".to_string(), "B3".to_string()];
        let mut fetch_calls: Vec<String> = Vec::new();
        let result = run_batch(
            codes,
            "GB".to_string(),
            |code: String, _cc: String| {
                fetch_calls.push(code.clone());
                async move {
                    match code.as_str() {
                        "B1" => Ok(vec![product("B1")]),
                        "B2" => Err(FetchError::Other("网络错误".to_string())),
                        _ => Ok(vec![]),
                    }
                }
            },
            BatchConfig {
                request_delay: Duration::ZERO,
            },
            |_current, _total, _code, _status| {},
        )
        .await;

        // 调用顺序与输入一致
        assert_eq!(fetch_calls, vec!["B1", "B2", "B3"]);
        assert_eq!(result.total, 3);
        assert_eq!(result.success, 2);
        assert_eq!(result.failed, 1);
        assert_eq!(result.results.len(), 3);
        assert!(result.results[0].found());
        assert_eq!(result.results[1].error.as_deref(), Some("网络错误"));
        assert!(!result.results[2].found());
        assert!(result.results[2].error.is_none());
    }

    #[tokio::test]
    async fn batch_reports_progress_per_code() {
        let codes = vec!["B1".to_string(), "B2".to_string()];
        let mut progress: Vec<(usize, usize, String, String)> = Vec::new();
        let _ = run_batch(
            codes,
            "GB".to_string(),
            |code: String, _cc: String| async move {
                if code == "B1" {
                    Ok(vec![product("B1")])
                } else {
                    Err(FetchError::Other("查询失败".to_string()))
                }
            },
            BatchConfig {
                request_delay: Duration::ZERO,
            },
            |current, total, code, status| {
                progress.push((current, total, code.to_string(), status.to_string()));
            },
        )
        .await;

        assert_eq!(
            progress,
            vec![
                (1, 2, "B1".to_string(), "success".to_string()),
                (2, 2, "B2".to_string(), "error".to_string()),
            ]
        );
    }

    #[tokio::test]
    async fn pause_preserves_hits_and_stops_dispatch() {
        let mut calls = 0;
        let result = run_batch(
            vec!["a".into(), "b".into(), "c".into()],
            "GB".into(),
            |code, _| {
                calls += 1;
                async move {
                    if code == "a" {
                        Ok(vec![product(&code)])
                    } else {
                        Err(FetchError::Paused("HTTP 429".into()))
                    }
                }
            },
            BatchConfig {
                request_delay: Duration::ZERO,
            },
            |_, _, _, _| {},
        )
        .await;
        assert_eq!(calls, 2);
        assert!(result.results[0].found());
        assert_eq!(result.results[1].error.as_deref(), Some("HTTP 429"));
        assert!(result.results[2]
            .error
            .as_ref()
            .unwrap()
            .starts_with("未查询"));
        assert_eq!(result.failed, 2);
    }

    #[tokio::test]
    async fn batch_skips_blank_codes() {
        let codes = vec!["  ".to_string(), "B1".to_string(), String::new()];
        let mut fetch_calls: Vec<String> = Vec::new();
        let result = run_batch(
            codes,
            "GB".to_string(),
            |code: String, _cc: String| {
                fetch_calls.push(code.clone());
                async move { Ok(vec![product(&code)]) }
            },
            BatchConfig {
                request_delay: Duration::ZERO,
            },
            |_c, _t, _code, _s| {},
        )
        .await;

        // 空白码被过滤，不发起请求
        assert_eq!(fetch_calls, vec!["B1"]);
        assert_eq!(result.total, 1);
        assert_eq!(result.success, 1);
    }

    #[tokio::test]
    async fn batch_empty_input_returns_empty_result() {
        let result = run_batch(
            vec![],
            "GB".to_string(),
            |_code: String, _cc: String| async move { Ok(vec![]) },
            BatchConfig {
                request_delay: Duration::ZERO,
            },
            |_c, _t, _code, _s| {},
        )
        .await;
        assert_eq!(result.total, 0);
        assert!(result.results.is_empty());
    }
    #[tokio::test]
    async fn batch_cancel_stops_early_and_returns_partial_results() {
        let flag = Arc::new(AtomicBool::new(false));
        let notify = Arc::new(Notify::new());
        let flag_in_fetch = flag.clone();
        let notify_in_fetch = notify.clone();

        let result = run_batch_cancellable(
            vec!["B1".to_string(), "B2".to_string(), "B3".to_string()],
            "GB".to_string(),
            move |code: String, _cc: String| {
                let flag = flag_in_fetch.clone();
                let notify = notify_in_fetch.clone();
                async move {
                    if code == "B1" {
                        flag.store(true, Ordering::SeqCst);
                        notify.notify_waiters();
                    }
                    Ok(vec![product(&code)])
                }
            },
            BatchConfig {
                request_delay: Duration::ZERO,
            },
            |_c, _t, _code, _s| {},
            Some((flag, notify)),
        )
        .await;

        assert!(result.cancelled);
        assert_eq!(result.total, 1);
        assert_eq!(result.success, 1);
        assert_eq!(result.failed, 0);
        assert_eq!(result.results[0].code, "B1");
    }

    #[tokio::test]
    async fn batch_cancel_wakes_during_delay() {
        let flag = Arc::new(AtomicBool::new(false));
        let notify = Arc::new(Notify::new());
        let flag_task = flag.clone();
        let notify_task = notify.clone();

        let cancel_handle = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            flag_task.store(true, Ordering::SeqCst);
            notify_task.notify_waiters();
        });

        let start = std::time::Instant::now();
        let result = run_batch_cancellable(
            vec!["B1".to_string(), "B2".to_string()],
            "GB".to_string(),
            |code: String, _cc: String| async move { Ok(vec![product(&code)]) },
            BatchConfig {
                request_delay: Duration::from_secs(30),
            },
            |_c, _t, _code, _s| {},
            Some((flag, notify)),
        )
        .await;
        cancel_handle.await.unwrap();

        assert!(result.cancelled);
        assert_eq!(result.total, 1);
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}

use crate::models::revcal::{parse_search_response, FetchError, RevCalProduct};
use std::time::Duration;
use std::time::Instant;
use tokio::sync::Mutex;
use wreq::Client;
use wreq_util::Emulation;

const BASE_URL: &str = "https://sellercentral.amazon.fr";

#[derive(Default)]
struct Cooldown {
    until: Option<Instant>,
    failures: u32,
}

impl Cooldown {
    fn http_error(&mut self, code: u16, retry_after: Option<&str>) -> FetchError {
        let reason = match code {
            429 => "接口限流",
            401 | 403 => "接口拒绝访问",
            502..=504 => "服务暂不可用",
            _ => return FetchError::Other(format!("接口返回 HTTP {code}")),
        };
        let seconds = self.pause(retry_after);
        FetchError::Paused(format!("{reason}（HTTP {code}），请在 {seconds} 秒后补查"))
    }

    fn remaining(&self) -> Option<u64> {
        self.until?
            .checked_duration_since(Instant::now())
            .map(|d| d.as_secs() + u64::from(d.subsec_nanos() > 0))
    }

    fn pause(&mut self, retry_after: Option<&str>) -> u64 {
        let fallback = 60 << self.failures.min(3);
        self.failures = self.failures.saturating_add(1);
        let seconds = parse_retry_after(retry_after).unwrap_or(fallback).max(1);
        let now = Instant::now();
        self.until = now
            .checked_add(Duration::from_secs(seconds))
            .or_else(|| now.checked_add(Duration::from_secs(fallback)));
        self.remaining().unwrap_or(1)
    }
}

fn parse_retry_after(value: Option<&str>) -> Option<u64> {
    let value = value?.trim();
    if let Ok(seconds) = value.parse() {
        return Some(seconds);
    }
    let until = chrono::DateTime::parse_from_rfc2822(value).ok()?;
    (until.timestamp() - chrono::Utc::now().timestamp())
        .try_into()
        .ok()
}

/// revcalpublic 公开接口客户端（无需登录态）。
/// 通过 wreq 模拟 Chrome 的 TLS/HTTP2 指纹与默认请求头（UA 由预设提供），
/// 避免被 Amazon 边缘节点按非浏览器指纹拒连；Referer 单独补上以贴合页面 XHR 流量。
pub struct RevCalClient {
    client: Client,
    locale: String,
    cooldown: Mutex<Cooldown>,
}

impl RevCalClient {
    pub fn new() -> Result<Self, String> {
        let client = Client::builder()
            .emulation(Emulation::Chrome149)
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| format!("创建 HTTP 客户端失败: {}", e))?;
        Ok(Self {
            client,
            cooldown: Mutex::default(),
            locale: "fr-FR".to_string(),
        })
    }

    /// 查询单个关键词（ASIN/UPC/EAN/ISBN/标题），返回商品列表；空列表表示未找到。
    pub async fn search(
        &self,
        keywords: &str,
        country_code: &str,
    ) -> Result<Vec<RevCalProduct>, FetchError> {
        // 单查和所有批次共用客户端。锁覆盖请求，冷却结束时只有一条请求试探恢复。
        let mut cooldown = self.cooldown.lock().await;
        if let Some(seconds) = cooldown.remaining() {
            return Err(FetchError::Paused(format!(
                "未查询：接口暂停中，请在 {seconds} 秒后补查"
            )));
        }
        let url = format!(
            "{}/rcpublic/searchproduct?countryCode={}&locale={}",
            BASE_URL, country_code, self.locale
        );
        let body = serde_json::json!({
            "keywords": keywords,
            "countryCode": country_code,
            "searchType": "GENERAL",
            "pageOffset": 1
        });
        let resp = self
            .client
            .post(&url)
            .header("accept", "application/json, text/plain, */*")
            .header("referer", format!("{}/revcalpublic?lang=fr_FR", BASE_URL))
            .header("accept-language", "fr-FR,fr;q=0.9,en;q=0.8")
            .json(&body)
            .send()
            .await
            .map_err(|e| FetchError::Other(format!("网络错误: {}", e)))?;

        let status = resp.status();

        if !status.is_success() {
            let code = status.as_u16();
            return Err(cooldown.http_error(
                code,
                resp.headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok()),
            ));
        }
        let text = resp
            .text()
            .await
            .map_err(|e| FetchError::Other(format!("读取响应失败: {}", e)))?;
        let products = parse_search_response(&text).map_err(FetchError::Other)?;
        *cooldown = Cooldown::default();
        Ok(products)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_formats_and_fallback() {
        assert_eq!(parse_retry_after(Some(" 75 ")), Some(75));
        assert_eq!(parse_retry_after(Some("invalid")), None);
        let later = chrono::Utc::now() + chrono::Duration::seconds(120);
        let date = later.format("%a, %d %b %Y %H:%M:%S GMT").to_string();
        assert!((118..=120).contains(&parse_retry_after(Some(&date)).unwrap()));
        let mut c = Cooldown::default();
        assert_eq!(c.pause(None), 60);
        assert_eq!(c.pause(None), 120);
        assert_eq!(c.pause(Some("3600")), 3600);
        c.until = Some(Instant::now() - Duration::from_secs(1));
        assert!(c.remaining().is_none());
    }

    #[tokio::test]
    async fn service_errors_block_subsequent_search_before_network() {
        let client = RevCalClient::new().unwrap();
        for code in [429, 503, 403] {
            let err = client.cooldown.lock().await.http_error(code, Some("90"));
            assert!(matches!(err, FetchError::Paused(_)));
            assert!(err.to_string().contains(&code.to_string()));
            let blocked = client.search("unused", "GB").await.unwrap_err();
            assert!(blocked.to_string().starts_with("未查询："));
        }
        let mut c = Cooldown::default();
        assert!(matches!(c.http_error(400, None), FetchError::Other(_)));
        assert!(c.remaining().is_none());
    }

    /// 真实接口冒烟测试（需联网，默认忽略）：cargo test --lib revcal -- --ignored
    #[tokio::test]
    #[ignore]
    async fn live_search_returns_product() {
        let client = RevCalClient::new().expect("客户端创建应成功");
        let products = client
            .search("B0GD7VRN9V", "GB")
            .await
            .expect("真实接口查询应成功");
        assert_eq!(products.len(), 1);
        assert_eq!(products[0].asin, "B0GD7VRN9V");
        // 价格随市场波动，只断言存在；尺寸是稳定物理属性，断言精确值
        assert!(products[0].price.is_some(), "价格字段应存在");
        assert_eq!(products[0].length, Some(20.2001));
    }

    /// 10 码真实批量稳定性验证（需联网，默认忽略）：
    /// cargo test --lib live_batch -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn live_batch_10_codes_stability() {
        use crate::commands::revcal::batch::{run_batch, BatchConfig};
        use std::time::Duration;

        let client = RevCalClient::new().expect("客户端创建应成功");

        // 先用标题搜索采集 9 个真实 ASIN，加上用户示例码凑 10 个，保证都是有效码
        let seed = client
            .search("echo dot", "GB")
            .await
            .expect("种子搜索应成功");
        assert!(seed.len() >= 9, "种子搜索应至少返回 9 个商品");
        let mut codes: Vec<String> = seed.iter().map(|p| p.asin.clone()).take(9).collect();
        codes.insert(0, "B0GD7VRN9V".to_string());
        println!("待查编码: {:?}", codes);

        let started = std::time::Instant::now();
        let result = run_batch(
            codes,
            "GB".to_string(),
            |code: String, cc: String| {
                let client = &client;
                async move { client.search(&code, &cc).await }
            },
            BatchConfig {
                request_delay: Duration::from_millis(800),
            },
            |current, total, code, status| {
                println!("[{}/{}] {} → {}", current, total, code, status);
            },
        )
        .await;

        println!(
            "\n=== 结果汇总（耗时 {:.1}s）===",
            started.elapsed().as_secs_f32()
        );
        for r in &result.results {
            let title = |t: &str| t.chars().take(36).collect::<String>();
            match (&r.error, r.products.first()) {
                (None, Some(p)) => println!(
                    "✅ {} | {}… | 价 {} {:?} | {:?}×{:?}×{:?}{:?} / {:?}{:?}",
                    r.code,
                    title(&p.title),
                    p.currency.as_deref().unwrap_or("?"),
                    p.price,
                    p.length,
                    p.width,
                    p.height,
                    p.dimension_unit,
                    p.weight,
                    p.weight_unit
                ),
                (Some(e), _) => println!("❌ {} | {}", r.code, e),
                _ => println!("⚠️ {} | 未找到", r.code),
            }
        }
        println!(
            "总计 {} | 成功 {} | 失败 {}",
            result.total, result.success, result.failed
        );
        assert_eq!(result.failed, 0, "10 个真实有效码批量查询不应有失败");
    }
}

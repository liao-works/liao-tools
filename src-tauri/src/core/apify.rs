use serde_json::Value;
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

static NEXT_ACCOUNT_INDEX: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApifyAccount {
    pub id: String,
    pub token: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutcome {
    Ready,
    Cooldown(i64),
    Skip(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolReport {
    pub checked: usize,
    pub earliest_cooldown: Option<i64>,
    pub reasons: Vec<String>,
}

pub fn sort_accounts(accounts: &mut [ApifyAccount]) {
    accounts.sort_by(|a, b| match (a.id.parse::<u64>(), b.id.parse::<u64>()) {
        (Ok(na), Ok(nb)) => na.cmp(&nb).then_with(|| a.id.cmp(&b.id)),
        (Ok(_), Err(_)) => std::cmp::Ordering::Less,
        (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
        (Err(_), Err(_)) => a
            .id
            .to_ascii_lowercase()
            .cmp(&b.id.to_ascii_lowercase())
            .then_with(|| a.id.cmp(&b.id)),
    });
}

#[cfg(windows)]
pub fn load_accounts() -> Vec<ApifyAccount> {
    use windows::{
        core::HSTRING,
        Win32::Security::Credentials::{
            CredEnumerateW, CredFree, CREDENTIALW, CRED_ENUMERATE_FLAGS, CRED_TYPE_GENERIC,
        },
    };
    const PREFIX: &str = "LiaoTools.Apify.";
    let filter = HSTRING::from("LiaoTools.Apify.*");
    let mut count: u32 = 0;
    let mut ptr: *mut *mut CREDENTIALW = std::ptr::null_mut();
    let mut accounts = Vec::new();
    // CredEnumerateW owns the returned array buffer until CredFree; copy all strings before releasing.
    unsafe {
        if CredEnumerateW(&filter, CRED_ENUMERATE_FLAGS(0), &mut count, &mut ptr).is_err() {
            return accounts;
        }
        if ptr.is_null() {
            return accounts;
        }
        let entries = std::slice::from_raw_parts(ptr, count as usize);
        for &entry_ptr in entries {
            if entry_ptr.is_null() {
                continue;
            }
            let c = &*entry_ptr;
            if c.Type != CRED_TYPE_GENERIC || c.TargetName.is_null() {
                continue;
            }
            let Ok(target) = c.TargetName.to_string() else {
                continue;
            };
            let Some(id) = target
                .strip_prefix(PREFIX)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if c.CredentialBlob.is_null() || c.CredentialBlobSize % 2 != 0 {
                continue;
            }
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            let words: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            let Ok(raw) = String::from_utf16(&words) else {
                continue;
            };
            let token = raw.trim_end_matches('\0').trim();
            if token.is_empty() {
                continue;
            }
            accounts.push(ApifyAccount {
                id: id.to_string(),
                token: token.to_string(),
            });
        }
        CredFree(ptr.cast());
    }
    sort_accounts(&mut accounts);
    accounts
}

#[cfg(not(windows))]
pub fn load_accounts() -> Vec<ApifyAccount> {
    const PREFIX: &str = "LIAO_APIFY_TOKEN_";
    let mut accounts: Vec<ApifyAccount> = std::env::vars()
        .filter_map(|(key, value)| {
            let id = key.strip_prefix(PREFIX)?.trim();
            let token = value.trim();
            if id.is_empty() || token.is_empty() {
                return None;
            }
            Some(ApifyAccount {
                id: id.to_string(),
                token: token.to_string(),
            })
        })
        .collect();
    sort_accounts(&mut accounts);
    accounts
}

pub async fn send_json(req: reqwest::RequestBuilder) -> Result<Value, String> {
    let r = req
        .send()
        .await
        .map_err(|_| "Apify 网络错误，请先查看运行记录再重试，避免重复扣费")?;
    if !r.status().is_success() {
        return Err(format!(
            "Apify HTTP {}，请检查凭据、用量和运行记录",
            r.status().as_u16()
        ));
    }
    r.json().await.map_err(|_| "Apify 响应格式错误".into())
}

async fn get_checked(client: &reqwest::Client, url: &str, token: &str) -> Result<Value, CheckOutcome> {
    let resp = client
        .get(url)
        .bearer_auth(token)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| CheckOutcome::Skip("网络错误".into()))?;
    let status = resp.status();
    if matches!(status.as_u16(), 401 | 403) {
        return Err(CheckOutcome::Skip("凭据无效或无权限".into()));
    }
    if !status.is_success() {
        return Err(CheckOutcome::Skip(format!("HTTP {}", status.as_u16())));
    }
    resp.json()
        .await
        .map_err(|_| CheckOutcome::Skip("响应格式错误".into()))
}

pub async fn check_free_balance(
    client: &reqwest::Client,
    token: &str,
    required_cents: usize,
) -> CheckOutcome {
    let (me_res, limits_res) = tokio::join!(
        get_checked(client, "https://api.apify.com/v2/users/me", token),
        get_checked(client, "https://api.apify.com/v2/users/me/limits", token),
    );
    let me = match me_res {
        Ok(v) => v,
        Err(skip) => return skip,
    };
    let limits = match limits_res {
        Ok(v) => v,
        Err(skip) => return skip,
    };
    if me["data"]["plan"]["id"] != "FREE" {
        return CheckOutcome::Skip("非 Free 套餐".into());
    }
    let cap = limits["data"]["limits"]["maxMonthlyUsageUsd"]
        .as_f64()
        .unwrap_or(0.)
        .min(5.);
    let Some(used) = limits["data"]["current"]["monthlyUsageUsd"].as_f64() else {
        return CheckOutcome::Skip("无法核实余额".into());
    };
    if cap - used + 1e-9 < required_cents as f64 / 100. {
        return CheckOutcome::Skip("免费余额不足".into());
    }
    CheckOutcome::Ready
}

pub async fn select_from_pool<F, Fut>(
    accounts: &[ApifyAccount],
    cursor: &AtomicUsize,
    advance_cursor: bool,
    mut check: F,
) -> Result<ApifyAccount, PoolReport>
where
    F: FnMut(&ApifyAccount) -> Fut,
    Fut: Future<Output = CheckOutcome>,
{
    if accounts.is_empty() {
        return Err(PoolReport {
            checked: 0,
            earliest_cooldown: None,
            reasons: vec![],
        });
    }
    let n = accounts.len();
    let start = if advance_cursor {
        cursor.fetch_add(1, Ordering::Relaxed)
    } else {
        cursor.load(Ordering::Relaxed)
    } % n;
    let mut earliest_cooldown: Option<i64> = None;
    let mut reasons = Vec::new();
    for offset in 0..n {
        let acc = &accounts[(start + offset) % n];
        match check(acc).await {
            CheckOutcome::Ready => {
                if advance_cursor && offset > 0 {
                    cursor.fetch_add(offset, Ordering::Relaxed);
                }
                return Ok(acc.clone());
            }
            CheckOutcome::Cooldown(ms) => {
                earliest_cooldown = Some(earliest_cooldown.map_or(ms, |e| e.min(ms)));
            }
            CheckOutcome::Skip(reason) => {
                reasons.push(format!("账号 {}: {reason}", acc.id));
            }
        }
    }
    Err(PoolReport {
        checked: n,
        earliest_cooldown,
        reasons,
    })
}

pub async fn acquire_account<F, Fut>(
    client: &reqwest::Client,
    required_cents: usize,
    mut extra_check: F,
) -> Result<ApifyAccount, String>
where
    F: FnMut(&str) -> Fut,
    Fut: Future<Output = CheckOutcome>,
{
    let accounts = load_accounts();
    let total = accounts.len();
    let selected = select_from_pool(&accounts, &NEXT_ACCOUNT_INDEX, true, |acc| {
        let client = client.clone();
        let token = acc.token.clone();
        let extra = extra_check(&acc.token);
        async move {
            match check_free_balance(&client, &token, required_cents).await {
                CheckOutcome::Ready => extra.await,
                other => other,
            }
        }
    })
    .await;
    match selected {
        Ok(acc) => {
            log::info!("Apify 轮转选中账号 {}（共 {} 个）", acc.id, total);
            Ok(acc)
        }
        Err(report) => Err(format_pool_error(&report)),
    }
}

pub async fn probe_pool<F, Fut>(
    client: &reqwest::Client,
    required_cents: usize,
    mut extra_check: F,
) -> Result<(), PoolReport>
where
    F: FnMut(&str) -> Fut,
    Fut: Future<Output = CheckOutcome>,
{
    let accounts = load_accounts();
    select_from_pool(&accounts, &NEXT_ACCOUNT_INDEX, false, |acc| {
        let client = client.clone();
        let token = acc.token.clone();
        let extra = extra_check(&acc.token);
        async move {
            match check_free_balance(&client, &token, required_cents).await {
                CheckOutcome::Ready => extra.await,
                other => other,
            }
        }
    })
    .await
    .map(|_| ())
}

pub fn format_pool_error(report: &PoolReport) -> String {
    if report.checked == 0 {
        #[cfg(windows)]
        return "未配置 Apify 账号（请在 Windows 凭据管理器添加 LiaoTools.Apify.1 等普通凭据）".into();
        #[cfg(not(windows))]
        return "未配置 Apify 账号（请配置环境变量 LIAO_APIFY_TOKEN_1 等）".into();
    }
    if let Some(ms) = report.earliest_cooldown {
        let time = chrono::DateTime::from_timestamp_millis(ms)
            .map(|dt| {
                dt.with_timezone(&chrono::Local)
                    .format("%m-%d %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_else(|| "稍后".into());
        return format!(
            "HPL 免费次数已用完（已检查 {} 个账号），预计 {} 可再查，请先使用官网",
            report.checked, time
        );
    }
    if !report.reasons.is_empty() && report.reasons.iter().all(|r| r.contains("免费余额不足"))
    {
        return format!(
            "Apify 免费余额不足（已检查 {} 个账号），已停止提交",
            report.checked
        );
    }
    let detail = report
        .reasons
        .iter()
        .take(3)
        .cloned()
        .collect::<Vec<_>>()
        .join("；");
    format!(
        "Apify 账号均不可用（已检查 {} 个账号：{}）",
        report.checked, detail
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acc(id: &str, token: &str) -> ApifyAccount {
        ApifyAccount {
            id: id.into(),
            token: token.into(),
        }
    }

    #[test]
    fn sort_accounts_orders_numeric_then_alpha() {
        let mut list = vec![
            acc("beta", "t"),
            acc("10", "t"),
            acc("Alpha", "t"),
            acc("2", "t"),
            acc("1", "t"),
        ];
        sort_accounts(&mut list);
        let ids: Vec<&str> = list.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["1", "2", "10", "Alpha", "beta"]);
    }

    #[tokio::test]
    async fn select_from_pool_rotates_round_robin() {
        let pool = vec![acc("1", "tok1"), acc("2", "tok2"), acc("3", "tok3")];
        let cursor = AtomicUsize::new(0);
        let mut got = Vec::new();
        for _ in 0..4 {
            let selected = select_from_pool(&pool, &cursor, true, |_| async { CheckOutcome::Ready })
                .await
                .unwrap();
            got.push(selected.id);
        }
        assert_eq!(got, vec!["1", "2", "3", "1"]);
    }

    #[tokio::test]
    async fn select_from_pool_skips_exhausted_and_advances_cursor() {
        let pool = vec![acc("1", "tok1"), acc("2", "tok2"), acc("3", "tok3")];
        let cursor = AtomicUsize::new(0);
        let first = select_from_pool(&pool, &cursor, true, |a| {
            let id = a.id.clone();
            async move {
                if id == "1" {
                    CheckOutcome::Skip("免费余额不足".into())
                } else {
                    CheckOutcome::Ready
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(first.id, "2");
        let second = select_from_pool(&pool, &cursor, true, |_| async { CheckOutcome::Ready })
            .await
            .unwrap();
        assert_eq!(second.id, "3");
    }

    #[tokio::test]
    async fn select_from_pool_returns_earliest_cooldown_when_all_limited() {
        let pool = vec![acc("1", "tok1"), acc("2", "tok2"), acc("3", "tok3")];
        let cursor = AtomicUsize::new(0);
        let err = select_from_pool(&pool, &cursor, true, |a| {
            let id = a.id.clone();
            async move {
                match id.as_str() {
                    "1" => CheckOutcome::Cooldown(2000),
                    "2" => CheckOutcome::Cooldown(1000),
                    _ => CheckOutcome::Skip("免费余额不足".into()),
                }
            }
        })
        .await
        .unwrap_err();
        assert_eq!(err.checked, 3);
        assert_eq!(err.earliest_cooldown, Some(1000));
        assert_eq!(err.reasons, vec!["账号 3: 免费余额不足"]);
    }

    #[tokio::test]
    async fn probe_does_not_advance_cursor() {
        let pool = vec![acc("1", "tok1"), acc("2", "tok2")];
        let cursor = AtomicUsize::new(0);
        let probed = select_from_pool(&pool, &cursor, false, |_| async { CheckOutcome::Ready })
            .await
            .unwrap();
        assert_eq!(probed.id, "1");
        assert_eq!(cursor.load(Ordering::Relaxed), 0);
        let next = select_from_pool(&pool, &cursor, true, |_| async { CheckOutcome::Ready })
            .await
            .unwrap();
        assert_eq!(next.id, "1");
        assert_eq!(cursor.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn format_pool_error_never_leaks_tokens() {
        let secret = "apify_api_SUPERSECRET_12345";
        let empty = PoolReport {
            checked: 0,
            earliest_cooldown: None,
            reasons: vec![],
        };
        assert!(format_pool_error(&empty).contains("未配置 Apify 账号"));

        let exhausted = PoolReport {
            checked: 2,
            earliest_cooldown: None,
            reasons: vec!["账号 1: 免费余额不足".into(), "账号 2: 免费余额不足".into()],
        };
        let msg_exhausted = format_pool_error(&exhausted);
        assert!(msg_exhausted.contains("免费余额不足"));
        assert!(!msg_exhausted.contains(secret));

        let mixed = PoolReport {
            checked: 4,
            earliest_cooldown: None,
            reasons: vec![
                "账号 1: 凭据无效或无权限".into(),
                "账号 2: 非 Free 套餐".into(),
                "账号 3: 网络错误".into(),
                "账号 4: HTTP 500".into(),
            ],
        };
        let msg_mixed = format_pool_error(&mixed);
        assert!(msg_mixed.contains("已检查 4 个账号"));
        assert!(msg_mixed.contains("账号 1"));
        assert!(msg_mixed.contains("账号 3"));
        assert!(!msg_mixed.contains("账号 4"));
        assert!(!msg_mixed.contains(secret));

        let cooldown = PoolReport {
            checked: 2,
            earliest_cooldown: Some(1_700_000_000_000),
            reasons: vec![],
        };
        assert!(format_pool_error(&cooldown).contains("HPL 免费次数已用完"));
    }

    #[test]
    #[ignore = "读取本机凭据名称，不输出密钥也不消耗额度"]
    fn live_discover_windows_accounts() {
        let accounts = load_accounts();
        let ids: Vec<&str> = accounts.iter().map(|a| a.id.as_str()).collect();
        println!("discovered {} Apify account(s): {:?}", accounts.len(), ids);
        assert!(!accounts.is_empty());
    }
}

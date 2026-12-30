use crate::core::apify::{acquire_account, format_pool_error, probe_pool, send_json, CheckOutcome};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Sea,
    Cosco,
    Maersk,
    Cma,
    Anl,
    Cnc,
    Apl,
    Hpl,
    Oocl,
    Yml,
    Zim,
    Hmm,
    Whl,
    Pil,
    Sitc,
    Esl,
    Sml,
    Sinokor,
    Heunga,
    Parcel,
}

use crate::models::tracking::{Event, Shipment};

pub(super) fn field(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().trim().to_string()
}

fn parse(number: &str, item: &Value, source: Source) -> Shipment {
    let sea = source == Source::Sea;
    let failed = |s: &str| Shipment {
        row: super::empty_row(number, s.into()),
        events: vec![],
    };
    match item["type"].as_str() {
        Some("tracking") => {}
        Some("needsParams") => return failed("承运商需要额外资料，请到官网补充查询"),
        Some("noResult") => return failed("暂无轨迹，请检查单号或稍后再查"),
        _ => {
            return failed(match item["errorCode"].as_str() {
                Some("NOT_FOUND")
                    if item["carrier"] == "MSC" && item["numberType"] == "bill_of_lading" =>
                {
                    "MSC 未查到该提单，建议改用柜号查询或到官网核实"
                }
                Some("NOT_FOUND") => "船司暂无该票记录，请核对船司或单号",
                Some("NOT_REACHED") => "本次未查到该票，请检查可用额度",
                Some("UNSUPPORTED_CARRIER") => "暂不支持该船司，请使用官网",
                _ if item.is_null() => "未返回匹配单号，请核对后重试",
                _ => "未能取得轨迹，请改用官网核实",
            })
        }
    }
    let mut row = super::empty_row(number, String::new());
    row.error = None;
    row.status = field(item, "status");
    if sea {
        row.carrier = field(item, "carrier");
        row.latest_event_time = field(item, "statusDate");
        row.latest_event_location = field(item, "statusLocation");
        row.latest_event_description = row.status.clone();
        row.sub_status = ["vesselName", "voyage"]
            .iter()
            .map(|k| field(item, k))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" / ");
        let eta = field(item, "eta");
        if !eta.is_empty() {
            row.estimated_delivery = format!("到港 {eta}");
        }
    } else {
        row.carrier = field(&item["carrier"], "name");
        row.sub_status = field(item, "subStatus");
        let event = &item["latestEvent"];
        row.latest_event_time = field(event, "timeIso");
        row.latest_event_description = field(event, "description");
        row.latest_event_location = field(event, "location");
        row.transit_days = item["timeMetrics"]["daysOfTransit"].as_i64();
        let eta = &item["timeMetrics"]["estimatedDeliveryDate"];
        let mut dates = vec![field(eta, "from"), field(eta, "to")];
        dates.retain(|s| !s.is_empty());
        dates.dedup();
        row.estimated_delivery = dates.join(" ~ ");
    }
    if sea && row.carrier == "MSC" {
        return super::msc::details(row, item);
    }
    let mut events: Vec<_> = item["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| Event {
            time: field(v, if sea { "date" } else { "timeIso" }),
            place: field(v, "location"),
            description: field(v, "description"),
            planned: sea && v["isActual"] == false,
        })
        .filter(|e| !e.description.is_empty())
        .collect();
    if !sea {
        events.reverse();
    }
    if row.status.is_empty() && row.latest_event_description.is_empty() && events.is_empty() {
        return failed("暂无轨迹");
    }
    Shipment { row, events }
}

fn assemble(numbers: &[String], items: &[Value], source: Source) -> Vec<Shipment> {
    numbers
        .iter()
        .map(|n| {
            let hit = items
                .iter()
                .find(|r| field(r, "trackingNumber").eq_ignore_ascii_case(n));
            parse(n, hit.unwrap_or(&Value::Null), source)
        })
        .collect()
}

const HPL_ACTOR: &str = "muhammetakkurtt~hapag-lloyd-cargo-tracking-scraper";
static HPL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn hpl_history(client: &reqwest::Client, token: &str) -> Result<Option<i64>, String> {
    let history = send_json(
        client
            .get(format!(
                "https://api.apify.com/v2/acts/{HPL_ACTOR}/runs?desc=1&limit=10"
            ))
            .bearer_auth(token)
            .timeout(Duration::from_secs(12)),
    )
    .await?;
    super::hpl::available_at(&history, chrono::Utc::now().timestamp_millis())
}

#[tauri::command]
pub async fn tracking_hpl_available_at() -> Result<Option<i64>, String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "无法创建 Apify 客户端")?;
    match probe_pool(&client, 10, |token| {
        let client = client.clone();
        let token = token.to_string();
        async move {
            match hpl_history(&client, &token).await {
                Ok(None) => CheckOutcome::Ready,
                Ok(Some(ms)) => CheckOutcome::Cooldown(ms),
                Err(e) => CheckOutcome::Skip(e),
            }
        }
    })
    .await
    {
        Ok(()) => Ok(None),
        Err(report) if report.earliest_cooldown.is_some() => Ok(report.earliest_cooldown),
        Err(report) => Err(format_pool_error(&report)),
    }
}

#[tauri::command]
pub async fn tracking_apify_query(
    numbers: Vec<String>,
    source: Source,
) -> Result<Vec<Shipment>, String> {
    let numbers = super::normalize_numbers(&numbers);
    if numbers.is_empty()
        || numbers.len() > 40
        || numbers
            .iter()
            .any(|n| !(5..=40).contains(&n.len()) || !n.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err("请提交 1 至 40 个单号，每个为 5 至 40 位字母或数字".into());
    }
    if matches!(
        source,
        Source::Oocl
            | Source::Whl
            | Source::Hmm
            | Source::Zim
            | Source::Pil
            | Source::Sitc
            | Source::Esl
            | Source::Yml
    ) && numbers.len() > 10
    {
        return Err("单个船司每批最多 10 票".into());
    }
    let korean = match source {
        Source::Sml => Some(("SMLM", "森罗商船 SML")),
        Source::Sinokor => Some(("SNKO", "长锦商船 SINOKOR")),
        Source::Heunga => Some(("HASL", "兴亚海运 HEUNG-A")),
        _ => None,
    };
    let body = if let Some((code, _)) = korean {
        if numbers.len() > 10 || numbers.iter().any(|n| !super::carriers::is_box(n)) {
            return Err("每家船司每批仅支持 1 至 10 个柜号".into());
        }
        // 显式指定船司，不允许自动路由至其他收费 Actor。
        json!({"numbers":numbers.join(","),"carrier":code})
    } else if source == Source::Whl {
        json!({"trackingNumbers":numbers,"includeDetails":true})
    } else if source == Source::Yml {
        json!({"containers":numbers,"maxRequestRetries":1})
    } else if matches!(
        source,
        Source::Hmm | Source::Zim | Source::Pil | Source::Sitc | Source::Esl
    ) {
        json!({"trackingNumbers":numbers})
    } else if source == Source::Hpl {
        if numbers.len() > 3 {
            return Err("HPL 每次最多查询 3 个单号，请先选择要查询的单号".into());
        }
        json!({"trackingNumbers":numbers})
    } else if matches!(source, Source::Cma | Source::Anl | Source::Cnc | Source::Apl) {
        super::cma::input(source, &numbers)?
    } else if matches!(source, Source::Cosco | Source::Maersk) {
        super::ocean::input(source, &numbers)?
    } else {
        json!({"trackingNumbers":numbers,"maxItems":numbers.len()})
    };
    // 中远和马士基按实际返回的柜数计费，平台要求单次上限至少 50 美分。
    let (actor, memory, cents) = match source {
        Source::Cosco | Source::Maersk => {
            ("automation-lab~ocean-container-tracking-scraper", 2048, 50)
        }
        Source::Sml | Source::Sinokor | Source::Heunga => {
            ("worldly_sarinda_yjn~ocean-container-tracker", 512, 5)
        }
        Source::Oocl => ("memo23~oocl-cargo-tracking", 128, 5),
        Source::Yml => ("memo23~yang-ming-cargo-tracking", 1024, 5),
        Source::Whl => ("muhammetakkurtt~wanhai-cargo-tracking-scraper", 128, 20),
        Source::Hmm | Source::Zim | Source::Pil | Source::Sitc | Source::Esl => {
            let actor = match source {
                Source::Hmm => "muhammetakkurtt~hmm-cargo-tracking-scraper",
                Source::Zim => "muhammetakkurtt~zim-cargo-tracking-scraper",
                Source::Pil => "muhammetakkurtt~pil-cargo-tracking-scraper",
                Source::Sitc => "muhammetakkurtt~sitc-cargo-tracking-scraper",
                Source::Esl => "muhammetakkurtt~esl-cargo-tracking-scraper",
                _ => unreachable!(),
            };
            (actor, 128, if numbers.len() == 10 { 11 } else { 10 })
        }
        Source::Hpl => (HPL_ACTOR, 128, 10),
        Source::Cma | Source::Anl | Source::Cnc | Source::Apl => {
            ("memo23~cma-cgm-cargo-tracking", 2048, 5)
        }
        Source::Sea => (
            "scrapewise~container-tracking-scraper",
            256,
            (20 + 18 * numbers.len()).div_ceil(100),
        ),
        Source::Parcel => (
            "memo23~17track-scraper",
            128,
            (50 + 40 * numbers.len()).div_ceil(100),
        ),
    };
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(210))
        .build()
        .map_err(|_| "无法创建 Apify 客户端")?;
    let base = "https://api.apify.com/v2";
    let _guard = if source == Source::Hpl {
        Some(HPL_LOCK.try_lock().map_err(|_| "HPL 已有查询正在进行")?)
    } else {
        None
    };
    let account = if source == Source::Hpl {
        acquire_account(&client, cents, |token| {
            let client = client.clone();
            let token = token.to_string();
            async move {
                match hpl_history(&client, &token).await {
                    Ok(None) => CheckOutcome::Ready,
                    Ok(Some(ms)) => CheckOutcome::Cooldown(ms),
                    Err(e) => CheckOutcome::Skip(e),
                }
            }
        })
        .await?
    } else {
        acquire_account(&client, cents, |_| async { CheckOutcome::Ready }).await?
    };
    let token = account.token;
    let get = |path: &str| {
        client
            .get(format!("{base}/{path}"))
            .bearer_auth(&token)
            .timeout(Duration::from_secs(15))
    };

    if let Some((code, name)) = korean {
        // 明细另存于本次运行的 EVENTS.json，与摘要共用同一次扣费。
        let url=format!("{base}/acts/{actor}/runs?memory={memory}&timeout=180&maxTotalChargeUsd=0.{cents:02}&waitForFinish=60");
        let mut run = send_json(client.post(url).bearer_auth(&token).json(&body)).await?;
        for _ in 0..3 {
            let data = &run["data"];
            if !matches!(data["status"].as_str(), Some("READY" | "RUNNING")) {
                break;
            }
            let id = field(data, "id");
            if id.is_empty() {
                break;
            }
            run = send_json(
                get(&format!("actor-runs/{id}?waitForFinish=45")).timeout(Duration::from_secs(55)),
            )
            .await?;
        }
        let data = &run["data"];
        if data["status"] != "SUCCEEDED" {
            return Err("查询未完成，请先检查 Apify 运行记录再重试".into());
        }
        let ds = field(data, "defaultDatasetId");
        let kv = field(data, "defaultKeyValueStoreId");
        let (items, events) = tokio::join!(
            send_json(get(&format!("datasets/{ds}/items"))),
            send_json(get(&format!("key-value-stores/{kv}/records/EVENTS.json")))
        );
        let items = items.unwrap_or_default();
        let events = events.unwrap_or_default();
        if !items.is_array() && !events.is_array() {
            return Err("运行已完成，但读取结果失败，请查看 Apify 记录，避免重复扣费".into());
        }
        return Ok(super::carriers::korean(
            &numbers, code, name, &items, &events,
        ));
    }
    let url = format!(
        "{base}/acts/{actor}/run-sync-get-dataset-items?memory={memory}&timeout=180&maxTotalChargeUsd=0.{cents:02}"
    );
    let items = send_json(client.post(url).bearer_auth(token).json(&body)).await?;
    let data = items.as_array().ok_or("Apify 返回格式异常")?;
    if matches!(source, Source::Cosco | Source::Maersk) {
        return Ok(super::ocean::assemble(source, &numbers, data));
    }
    if source == Source::Hpl {
        return Ok(super::hpl::assemble(&numbers, data));
    }
    if matches!(source, Source::Cma | Source::Anl | Source::Cnc | Source::Apl) {
        return Ok(super::cma::assemble(source, &numbers, data));
    }
    if matches!(
        source,
        Source::Oocl
            | Source::Whl
            | Source::Hmm
            | Source::Zim
            | Source::Pil
            | Source::Sitc
            | Source::Esl
            | Source::Yml
    ) {
        return Ok(super::carriers::assemble(source, &numbers, data));
    }
    Ok(assemble(&numbers, data, source))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "需用户授权使用 Apify 免费额度"]
    async fn live_korean_carriers() {
        let mut out = Vec::new();
        for (source, n) in [
            (Source::Sml, "SMCU4506301"),
            (Source::Sinokor, "SKHU9817567"),
            (Source::Heunga, "HALU2109985"),
        ] {
            let res = tracking_apify_query(vec![n.into()], source).await;
            match res {
                Ok(rows) => {
                    let x = &rows[0];
                    println!(
                        "{n} events={} {} {:?}",
                        x.events.len(),
                        x.row.status,
                        x.row.error
                    );
                    out.extend(rows)
                }
                Err(e) => println!("{n} {e}"),
            }
        }
        let d = std::env::temp_dir();
        std::fs::write(
            d.join("kr31-render.json"),
            serde_json::to_vec(&out).unwrap(),
        )
        .unwrap();
        assert_eq!(out.len(), 3);
        assert!(out.iter().all(|s| s.events.len() > 1));
    }
    #[test]
    fn sea_distinguishes_planned_events() {
        let items = json!([{"type":"tracking","trackingNumber":"ONEU4743546","status":"Loaded","eta":"2027-02-01","events":[{"description":"Arrive","isActual":false}]}]);
        let rows = assemble(
            &["OTHER".into(), "oneu4743546".into()],
            items.as_array().unwrap(),
            Source::Sea,
        );
        assert!(rows[0].row.error.is_some());
        assert_eq!(rows[1].row.status, "Loaded");
        assert!(rows[1].events[0].planned);
        assert_eq!(rows[1].row.estimated_delivery, "到港 2027-02-01");
    }
    #[test]
    fn parcel_partial_and_success() {
        let missing = parse("UPS01", &json!({"type":"needsParams"}), Source::Parcel);
        assert!(missing.row.error.unwrap().contains("额外资料"));
        let ok = parse(
            "UPS02",
            &json!({"type":"tracking","carrier":{"name":"UPS"},"latestEvent":{"description":"Signed"},"events":[{"description":"Posted"},{"description":"Signed"}]}),
            Source::Parcel,
        );
        assert_eq!(ok.row.carrier, "UPS");
        assert_eq!(ok.events[0].description, "Signed");
    }

    #[test]
    #[ignore]
    fn replay_msc() {
        let dir = std::env::temp_dir();
        let items: Vec<Value> =
            serde_json::from_slice(&std::fs::read(dir.join("lt-msc-replay.json")).unwrap())
                .unwrap();
        let v = assemble(
            &[
                "MSCU5123452".into(),
                "MSCU5451404".into(),
                "MEDUUG990010".into(),
            ],
            &items,
            Source::Sea,
        );
        assert_eq!(v[0].events.len(), 6);
        assert_eq!(v[1].events.len(), 10);
        let sea = v[1].row.sea.as_ref().unwrap();
        assert_eq!(sea.bill, "MEDUADS92416");
        assert_eq!(sea.transfers, ["BUSAN, KR"]);
        assert_eq!(sea.voyages.len(), 4);
        assert!(sea.voyages[0].contains("MSC ALLEGRA"));
        assert!(v[2].row.error.as_ref().unwrap().contains("柜号"));
        std::fs::write(
            dir.join("lt-msc-render.json"),
            serde_json::to_vec(&v).unwrap(),
        )
        .unwrap();
        super::super::excel::export_results(
            &v.into_iter().map(|s| s.row).collect::<Vec<_>>(),
            dir.join("lt-msc-check.xlsx").to_str().unwrap(),
        )
        .unwrap();
    }

    #[tokio::test]
    #[ignore = "Read-only Apify run history, requires configured account"]
    async fn live_hpl_quota() {
        let next = tracking_hpl_available_at().await.unwrap();
        println!(
            "HPL available at (UTC): {:?}",
            next.and_then(chrono::DateTime::from_timestamp_millis)
        );
    }
}

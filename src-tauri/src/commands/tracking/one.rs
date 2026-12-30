//! ONE Cargo Tracking. Public web responses can change independently of the DCSA API.
use crate::models::tracking::{Event, SeaDetails, Shipment};
use reqwest::{Client, RequestBuilder};
use serde_json::{json, Value};
use std::time::Duration;

const BASE: &str = "https://ecomm.one-line.com/api/v2/edh";
const TRACK: &str = "containers/track-and-trace";

fn query_key(n: &str) -> Result<(&'static str, &str), String> {
    let id = n.strip_prefix("ONEY").unwrap_or(n);
    if id.len() == 12
        && id
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        Ok(("BKG_NO", id))
    } else if n.len() == 11
        && n.as_bytes()[..4].iter().all(u8::is_ascii_uppercase)
        && n.as_bytes()[4..].iter().all(u8::is_ascii_digit)
    {
        Ok(("CNTR_NO", n))
    } else {
        Err("请填写 ONE 的 12 位主提单号（可带 ONEY）或 11 位柜号".into())
    }
}
fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("").trim()
}

// ONE's port-local times carry a trailing Z. Keep the wall clock shown on the carrier page.
fn local(t: &str) -> String {
    t.get(..16).unwrap_or(t).replace('T', " ")
}

async fn fetch(req: RequestBuilder) -> Result<Value, String> {
    let res = req
        .send()
        .await
        .map_err(|_| "ONE 连接失败或超时，请稍后再试")?;
    if !res.status().is_success() {
        return Err(format!("ONE 官网返回 {}，请到官网核实", res.status()));
    }
    let body: Value = res
        .json()
        .await
        .map_err(|_| "ONE 官网未返回查询数据，请到官网核实")?;
    if body["code"] != 1 || !body["data"].is_array() {
        return Err("ONE 未能完成查询，请核对主提单号或柜号".into());
    }
    Ok(body)
}

fn check_items(data: &Value, key: &str, id: &str) -> Result<(), String> {
    let items = data["data"].as_array().ok_or("ONE 数据格式异常")?;
    if items.is_empty() {
        return Err("ONE 暂无记录，请核对船公司主提单号，货代分单无法查询".into());
    }
    if items.iter().any(|v| {
        s(
            v,
            if key == "CNTR_NO" {
                "containerNo"
            } else {
                "bookingNo"
            },
        ) != id
            || s(v, "bookingNo").is_empty()
            || s(v, "containerNo").is_empty()
    }) {
        return Err("ONE 返回的单号与输入不符或缺少柜号，请在官网核实".into());
    }
    if items
        .iter()
        .any(|v| s(v, "bookingNo") != s(&items[0], "bookingNo"))
    {
        return Err("该柜号对应多票货物，请使用 ONE 主提单号查询".into());
    }
    Ok(())
}

fn arrival(pod: &Value) -> String {
    let (date, actual, kind) = if !s(pod, "berthingDate").is_empty() {
        (
            s(pod, "berthingDate"),
            pod["isBerthingActual"] == true,
            "靠泊",
        )
    } else {
        (
            s(pod, "arrivalDate"),
            pod["isArrivalActual"] == true,
            "到港",
        )
    };
    if date.is_empty() {
        return String::new();
    }
    format!(
        "{}{} {}",
        if actual { "实际" } else { "预计" },
        kind,
        local(date)
    )
}

fn route(data: &Value, sea: &mut SeaDetails) -> String {
    let mut end = String::new();
    let mut names = Vec::new();
    for leg in data["data"].as_array().into_iter().flatten() {
        let pol = &leg["pol"];
        let pod = &leg["pod"];
        let name = format!(
            "{} {}",
            s(leg, "vesselEngName"),
            s(leg, "outboundConsortiumVoyage")
        );
        if names.is_empty() {
            sea.loading = s(pol, "locationName").into();
        }
        names.push(name.clone());
        sea.discharge = s(pod, "locationName").into();
        end = arrival(pod);
        let depart = if pol["isActual"] == true {
            "实际离港"
        } else {
            "预计离港"
        };
        sea.voyages.push(format!(
            "{name} · {} → {} · {depart} {} · {end}",
            s(pol, "locationName"),
            sea.discharge,
            local(s(pol, "date"))
        ));
    }
    sea.vessel = names.join(" / ");
    end
}

fn history(data: &Value, cn: &str) -> Vec<Event> {
    data["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["cargoTrackingShow"] != false && !s(e, "eventName").is_empty())
        .map(|e| Event {
            description: format!("{cn} · {}", s(e, "eventName")),
            time: local(s(e, "eventLocalPortDate")),
            place: s(&e["location"], "locationName").into(),
            planned: s(e, "triggerType") != "ACTUAL",
        })
        .collect()
}

async fn lookup(client: &Client, number: &str) -> Result<Shipment, String> {
    let (key, id) = query_key(number)?;
    let mut items = Vec::new();
    for page in 1..=4 {
        let body = fetch(client.post(format!("{BASE}/{TRACK}/search")).json(&json!({
            "page":page,"page_length":10,"filters":{"search_text":id,"search_type":key},
            "timestamp":chrono::Utc::now().timestamp_millis()
        })))
        .await?;
        check_items(&body, key, id)?;
        let total = body["total"].as_u64().ok_or("ONE 未返回记录总数")? as usize;
        if total > 40 {
            return Err("该票超过 40 个柜，请使用官网查询全部明细".into());
        }
        for v in body["data"].as_array().unwrap() {
            if items.iter().any(|other| {
                s(other, "containerNo") == s(v, "containerNo")
                    || s(other, "bookingNo") != s(v, "bookingNo")
            }) {
                return Err("ONE 返回重复柜号或不同提单，请核实".into());
            }
            items.push(v.clone());
        }
        if items.len() == total {
            break;
        }
        if page == 4 || items.len() > total {
            return Err("ONE 柜号列表不完整，请到官网核实".into());
        }
    }
    let first = &items[0];
    let booking = s(first, "bookingNo");
    let mut row = super::empty_row(number, String::new());
    row.error = None;
    row.carrier = "ONE 海洋网联".into();
    let mut sea = SeaDetails {
        discharge: s(&first["pod"], "locationName").into(),
        ..Default::default()
    };
    let mut events = Vec::new();
    let voyage = fetch(
        client
            .get(format!("{BASE}/vessel/track-and-trace/voyage-list"))
            .query(&[("booking_no", booking)]),
    )
    .await;
    if let Ok(v) = voyage {
        row.estimated_delivery = route(&v, &mut sea);
    }
    if sea.voyages.is_empty() {
        sea.notes.push("分段航程暂不可用".into());
    }
    row.sub_status = sea.vessel.clone();
    if items.len() == 1 {
        let latest = &first["latestEvent"];
        row.latest_event_description = s(latest, "eventName").into();
        row.latest_event_location = s(latest, "locationName").into();
        row.latest_event_time = local(s(latest, "date"));
        row.status = match row.latest_event_description.as_str() {
            "Empty Container Returned from Customer" => "已还空箱".into(),
            "" => "已查到柜号".into(),
            other => other.into(),
        };
        sea.weight = s(first, "weight").into();
    } else {
        row.status = format!("共 {} 个柜，详见各柜状态", items.len());
    }
    for v in &items {
        let cn = s(v, "containerNo");
        let latest = &v["latestEvent"];
        let mut size = s(v, "containerTypeSize").to_string();
        if items.len() > 1 {
            size.push_str(&format!(" {}", s(v, "weight")));
        }
        sea.containers.push([
            cn.into(),
            size,
            s(latest, "eventName").into(),
            local(s(latest, "date")),
        ]);
        let result = fetch(
            client
                .get(format!("{BASE}/{TRACK}/cop-events"))
                .query(&[("booking_no", booking), ("container_no", cn)]),
        )
        .await;
        let mut part = result.as_ref().map(|v| history(v, cn)).unwrap_or_default();
        if part.is_empty() {
            sea.notes.push(format!("{cn} 暂无轨迹明细"));
        }
        events.append(&mut part);
    }
    events.sort_by(|a, b| b.time.cmp(&a.time));
    row.sea = Some(sea);
    Ok(Shipment { row, events })
}

#[tauri::command]
pub async fn tracking_one_query(number: String) -> Result<Shipment, String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "无法创建 ONE 查询客户端")?;
    tokio::time::timeout(Duration::from_secs(90), lookup(&client, &number))
        .await
        .map_err(|_| "ONE 查询超时，请使用官网核实")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_identity() {
        assert_eq!(
            query_key("ONEYSZPGT9640300").unwrap(),
            ("BKG_NO", "SZPGT9640300")
        );
        assert_eq!(query_key("ONEU4743546").unwrap().0, "CNTR_NO");
        assert!(query_key("ONEY123").is_err());
        let v = json!({"data":[{"containerNo":"A","bookingNo":"B"},{"containerNo":"A","bookingNo":"C"}]});
        assert!(check_items(&v, "CNTR_NO", "A").is_err());
        assert!(check_items(&v, "BKG_NO", "D").is_err());
        assert!(check_items(&json!({"data":[]}), "BKG_NO", "X").is_err());
    }
    #[test]
    fn distinguishes_planned_and_local() {
        let v = json!({"data":[{"eventName":"Arrival","eventLocalPortDate":"2026-12-15T11:51:00Z","triggerType":"ESTIMATE"}]});
        let events = history(&v, "Box");
        assert_eq!(events[0].time, "2026-12-15 11:51");
        assert!(events[0].planned);
        assert!(
            arrival(&json!({"arrivalDate":"2027-01-01","isArrivalActual":false}))
                .starts_with("预计到港")
        );
    }
    #[tokio::test]
    #[ignore]
    async fn live_one() {
        let mut rows = vec![];
        for id in ["ONEYSZPGT9640300", "ONEU4743546"] {
            let result = tracking_one_query(id.into()).await.unwrap();
            let d = result.row.sea.as_ref().unwrap();
            assert_eq!(d.containers[0][0], "ONEU4743546");
            println!(
                "{} {} {} {} {}",
                id,
                result.row.status,
                result.row.estimated_delivery,
                result.events.len(),
                d.voyages.len()
            );
            assert!(!result.events.is_empty() && !d.voyages.is_empty());
            rows.push(result.row);
        }
        let p = std::env::temp_dir().join("liao-one-check.xlsx");
        super::super::excel::export_results(&rows, p.to_str().unwrap()).unwrap();
    }
}

//! 海杰航运（SLG）官网货物跟踪，公开 JSON 接口免登录免验证码。
use super::apify::field as f;
use crate::models::tracking::{Event, SeaDetails, Shipment};
use chrono::DateTime;
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::Duration;

const URL: &str = "https://www.slg-shipping.com/slg-sealegend-rest/containerDynamicForWeb/list.do";

fn slg_time(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if trimmed.len() >= 16 && (trimmed.contains('T') || trimmed.contains(' ')) {
            return trimmed[..16].replace('T', " ");
        }
        return trimmed.to_string();
    }
    if let Some(ms) = v.as_i64() {
        if let Some(dt) = DateTime::from_timestamp_millis(ms) {
            return dt.format("%Y-%m-%d %H:%M +00:00").to_string();
        }
    }
    String::new()
}

fn movement_label(code: &str) -> &str {
    let base = code.split("_TRANSFER").next().unwrap_or(code);
    match base {
        "OP" => "提取空箱",
        "OC" => "重柜进港",
        "VL" => "装船",
        "KH" => "船舶离港",
        "DG" => "船舶到港",
        "IC" => "卸船",
        "CA" => "货物到港",
        "ID" => "提柜出场",
        "MT" => "已还空箱",
        _ => base,
    }
}

fn add(list: &mut Vec<String>, v: String) {
    if !v.is_empty() && !list.contains(&v) {
        list.push(v);
    }
}

fn parse(number: &str, body: &Value) -> Result<Shipment, String> {
    let result = &body["result"];
    let containers = result["containerList"].as_array().filter(|a| !a.is_empty());
    if body["success"] != true || containers.is_none() {
        return Err("海杰航运未查到匹配记录，请核对提单号或柜号".into());
    }
    let pol = f(result, "pol");
    let por = f(result, "por");
    let pod = f(result, "pod");
    let del = f(result, "del");
    let mut sea = SeaDetails {
        bill: f(result, "bkgNo"),
        loading: if pol.is_empty() { por.clone() } else { pol },
        discharge: if pod.is_empty() { del.clone() } else { pod },
        quantity: f(result, "ctnSizeCount"),
        ..Default::default()
    };
    if !por.is_empty() && por != sea.loading {
        add(&mut sea.notes, format!("收货地 {por}"));
    }
    if !del.is_empty() && del != sea.discharge {
        add(&mut sea.notes, format!("交货地 {del}"));
    }

    let mut row = super::empty_row(number, String::new());
    row.carrier = "海杰航运 SLG".into();
    let by_box = super::carriers::is_box(number);
    let mut events = Vec::new();
    let mut ships = Vec::new();
    let mut arrivals = Vec::new();
    let mut seen = HashSet::new();

    for c in containers.unwrap() {
        let cn = f(c, "ctnno").to_uppercase();
        if cn.is_empty() || (by_box && cn != number) || !seen.insert(cn.clone()) {
            continue;
        }
        if let Some(ports) = c["tsPorts"].as_array() {
            if ports.len() > 2 {
                for p in &ports[1..ports.len() - 1] {
                    if let Some(name) = p.as_str() {
                        add(&mut sea.transfers, name.trim().to_string());
                    }
                }
            }
        }
        let mut last_time = String::new();
        let mut last_status = String::new();
        let mut arrival = None;
        let before = events.len();
        for n in c["nodeList"].as_array().into_iter().flatten() {
            let actual = slg_time(&n["actualDate"]);
            let estimate = slg_time(&n["estimateDate"]);
            if actual.is_empty() && estimate.is_empty() {
                continue;
            }
            let planned = actual.is_empty();
            let time = if planned { estimate } else { actual };
            let raw_code = f(n, "movementCode");
            let base = raw_code.split("_TRANSFER").next().unwrap_or(&raw_code);
            let act = movement_label(&raw_code);
            let place = f(n, "eventPort");
            let ship = format!("{} {}", f(n, "vesselName"), f(n, "voyageNo"))
                .trim()
                .to_string();
            if !ship.is_empty() && matches!(base, "VL" | "KH" | "DG" | "IC") {
                add(&mut ships, ship.clone());
            }
            if matches!(base, "KH" | "DG") {
                let phase = if planned { "预计" } else { "实际" };
                let prefix = [ship.as_str(), place.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                let line = if prefix.is_empty() {
                    format!("{phase}{act} {time}")
                } else {
                    format!("{prefix} · {phase}{act} {time}")
                };
                add(&mut sea.voyages, line);
                if base == "DG"
                    && (place.eq_ignore_ascii_case(&sea.discharge) || sea.discharge.is_empty())
                {
                    arrival = Some(format!("{phase}到港 {time}"));
                }
            }
            let desc = format!("{cn} · {act} {ship}").trim_end().to_string();
            if !planned && time >= last_time {
                last_time = time.clone();
                last_status = act.to_string();
                if time >= row.latest_event_time {
                    row.latest_event_time = time.clone();
                    row.latest_event_description = desc.clone();
                    row.latest_event_location = place.clone();
                }
            }
            events.push(Event {
                time,
                place,
                description: desc,
                planned,
            });
        }
        if let Some(a) = arrival {
            add(&mut arrivals, a);
        }
        if events.len() == before {
            sea.notes.push(format!("{cn} 暂无轨迹明细，请在官网补查。"));
        }
        sea.containers
            .push([cn, String::new(), last_status, last_time]);
    }

    if sea.containers.is_empty() {
        return Err("海杰航运未查到匹配柜号，请核对单号或到官网补查".into());
    }
    events.sort_by(|a, b| b.time.cmp(&a.time));
    row.error = None;
    let first = &sea.containers[0][2];
    row.status = if !first.is_empty() && sea.containers.iter().all(|c| c[2] == *first) {
        format!("{} 个柜 · {first}", sea.containers.len())
    } else {
        format!("{} 个柜 · 查看轨迹", sea.containers.len())
    };
    sea.vessel = ships.join(" / ");
    row.sub_status = sea.vessel.clone();
    row.estimated_delivery = arrivals.join(" · ");
    row.sea = Some(sea);
    Ok(Shipment { row, events })
}

async fn lookup(client: &Client, number: &str) -> Result<Shipment, String> {
    // 官网接口统一以 bkgNo 字段接收提单号、订舱号或柜号。
    let resp = client
        .post(URL)
        .header("Referer", "https://www.slg-shipping.com/")
        .json(&json!({ "bkgNo": number }))
        .send()
        .await
        .map_err(|_| "海杰航运官网暂时无法连接，请稍后重试")?;
    if !resp.status().is_success() {
        return Err(format!(
            "海杰航运官网返回 HTTP {}，请到官网核实",
            resp.status().as_u16()
        ));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|_| "海杰航运官网返回异常，请在官网补查")?;
    parse(number, &body)
}

#[tauri::command]
pub async fn tracking_slg_query(number: String) -> Result<Shipment, String> {
    if !(6..=30).contains(&number.len()) || !number.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("请输入海杰航运提单号、订舱号或柜号（6 至 30 位字母或数字）".into());
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| "无法初始化海杰航运查询")?;
    tokio::time::timeout(Duration::from_secs(35), lookup(&client, &number))
        .await
        .map_err(|_| "海杰航运查询超时，请稍后重试")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multicontainer_transfers_epoch_and_planned() {
        let body = json!({
            "code": 200,
            "success": true,
            "result": {
                "bkgNo": "SLGS12345678",
                "por": "NINGBO",
                "pol": "SHANGHAI",
                "pod": "JEDDAH",
                "del": "RIYADH",
                "ctnSizeCount": "2X40HC",
                "containerList": [
                    {
                        "ctnno": "SLGU1234567",
                        "tsPorts": ["SHANGHAI", "PORT KLANG", "JEDDAH"],
                        "nodeList": [
                            {"movementCode": "OP", "actualDate": "2026-12-01T08:30:00", "eventPort": "NINGBO"},
                            {"movementCode": "KH_TRANSFER_0", "actualDate": 1765000000000_i64, "eventPort": "SHANGHAI", "vesselName": "SEA LEGEND", "voyageNo": "001W"},
                            {"movementCode": "DG_TRANSFER_1", "estimateDate": "2026-12-28T14:00:00", "eventPort": "JEDDAH", "vesselName": "SEA LEGEND", "voyageNo": "001W"}
                        ]
                    },
                    {
                        "ctnno": "SLGU7654321",
                        "tsPorts": [],
                        "nodeList": []
                    }
                ]
            }
        });
        let s = parse("SLGS12345678", &body).unwrap();
        let sea = s.row.sea.as_ref().unwrap();
        assert_eq!(sea.bill, "SLGS12345678");
        assert_eq!(sea.transfers, vec!["PORT KLANG"]);
        assert_eq!(sea.containers.len(), 2);
        assert_eq!(s.events.len(), 3);
        assert!(s.events.iter().any(|e| e.planned && e.description.contains("船舶到港")));
        assert!(s.events.iter().any(|e| e.time.ends_with("+00:00")));
        assert_eq!(s.row.estimated_delivery, "预计到港 2026-12-28 14:00");
        assert!(sea.notes.iter().any(|n| n.contains("收货地 NINGBO")));
        assert!(sea.notes.iter().any(|n| n.contains("交货地 RIYADH")));
        assert!(sea.notes.iter().any(|n| n.contains("SLGU7654321")));

        // 柜号查询应过滤其他柜。
        let by_box = parse("SLGU1234567", &body).unwrap();
        assert_eq!(by_box.row.sea.as_ref().unwrap().containers.len(), 1);
        assert!(parse("SLGU9999999", &body).is_err());
    }

    #[test]
    fn rejects_empty_result() {
        let body = json!({"code": 200, "success": true, "result": {"containerList": []}});
        assert!(parse("SLGU1234567", &body).is_err());
    }

    #[tokio::test]
    #[ignore = "访问海杰官网"]
    async fn live_slg_probe() {
        let err = tracking_slg_query("SLGU1234567".into()).await.err().unwrap();
        assert!(err.contains("未查到匹配记录"), "unexpected error: {err}");
    }
}

//! 硕佳航运（NNSL）官网货物跟踪，公开 JSON 接口免登录免验证码。
use super::apify::field as f;
use crate::models::tracking::{Event, SeaDetails, Shipment};
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::Duration;

const URL: &str = "https://eb-ca.newnewship.com/api/web/login/eb/ebUserManager/searchEbCargoTracking";

fn add(list: &mut Vec<String>, v: String) {
    if !v.is_empty() && !list.contains(&v) {
        list.push(v);
    }
}

fn event_desc(cn: &str, e: &Value) -> String {
    let status = f(e, "status");
    let mut parts = vec![cn.to_string()];
    if !status.is_empty() {
        parts.push(status.clone());
    }
    for key in ["loadEmptyInd", "obVoyCtrlSvvd", "marks"] {
        let val = f(e, key);
        if !val.is_empty() && !status.contains(&val) {
            parts.push(val);
        }
    }
    parts.join(" · ")
}

fn parse(number: &str, body: &Value) -> Result<Shipment, String> {
    let data = &body["data"];
    if body["success"] != true || data["success"] != true {
        let msg = f(data, "message");
        return Err(if msg.is_empty() {
            "硕佳航运未查到匹配记录，请核对提单号或柜号".into()
        } else {
            format!("硕佳航运未查到匹配记录：{msg}")
        });
    }
    let dto = &data["ebCargoTrackingDTO"];
    let list = data["ebCntrNumAndEqpEventLogDTOList"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if dto.is_null() && list.is_empty() {
        return Err("硕佳航运未查到匹配记录，请核对单号或到官网补查".into());
    }

    let bl_num = f(dto, "blNum");
    let bkg_num = f(dto, "bkgNum");
    let pol = f(dto, "firstPolEnnme");
    let por = f(dto, "porEnnme");
    let pod = f(dto, "lastPodEnnme");
    let fnd = f(dto, "fndEnnme");
    let vessel = f(dto, "obVoyCtrlSvvd");
    let dep = f(dto, "depDate").replace('T', " ");
    let dschg = f(dto, "dschgDt").replace('T', " ");

    let mut sea = SeaDetails {
        bill: if bl_num.is_empty() { bkg_num } else { bl_num },
        loading: if pol.is_empty() { por.clone() } else { pol },
        discharge: if pod.is_empty() { fnd.clone() } else { pod },
        vessel: vessel.clone(),
        ..Default::default()
    };
    if !por.is_empty() && por != sea.loading {
        add(&mut sea.notes, format!("收货地 {por}"));
    }
    if !fnd.is_empty() && fnd != sea.discharge {
        add(&mut sea.notes, format!("目的地 {fnd}"));
    }
    if !vessel.is_empty() || !dep.is_empty() || !dschg.is_empty() {
        let mut route = format!("{vessel} · {} → {}", sea.loading, sea.discharge)
            .trim_start_matches(" · ")
            .to_string();
        if !dep.is_empty() {
            route.push_str(&format!(" · 离港 {dep}"));
        }
        if !dschg.is_empty() {
            route.push_str(&format!(" · 卸船 {dschg}"));
        }
        add(&mut sea.voyages, route);
    }

    let mut row = super::empty_row(number, String::new());
    row.carrier = "硕佳航运 NNSL".into();
    if !dschg.is_empty() {
        row.estimated_delivery = format!("卸船 {dschg}");
    }

    let by_box = super::carriers::is_box(number);
    let mut events = Vec::new();
    let mut seen_boxes = HashSet::new();

    for item in list {
        let latest = &item["ebNewCntrNumEventLogDTO"];
        let history = item["ebOldCntrNumEventLogDTOList"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let cn = {
            let v = f(latest, "containerNo");
            if v.is_empty() {
                history
                    .first()
                    .map(|e| f(e, "containerNo"))
                    .unwrap_or_default()
            } else {
                v
            }
        }
        .to_uppercase();
        if cn.is_empty() || (by_box && cn != number) || !seen_boxes.insert(cn.clone()) {
            continue;
        }
        let mut size_type = f(latest, "sizeType");
        let mut last_time = String::new();
        let mut last_status = String::new();
        let mut seen_events = HashSet::new();

        for e in history.iter().chain(std::iter::once(latest)) {
            if e.is_null() {
                continue;
            }
            let time = f(e, "time").replace('T', " ");
            let place = f(e, "place");
            let status = f(e, "status");
            if time.is_empty() && status.is_empty() {
                continue;
            }
            if size_type.is_empty() {
                size_type = f(e, "sizeType");
            }
            if !seen_events.insert((time.clone(), place.clone(), status.clone())) {
                continue;
            }
            let desc = event_desc(&cn, e);
            if time >= last_time {
                last_time = time.clone();
                last_status = status;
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
                planned: false,
            });
        }
        sea.containers.push([cn, size_type, last_status, last_time]);
    }

    if sea.containers.is_empty() && sea.vessel.is_empty() && sea.loading.is_empty() {
        return Err("硕佳航运暂未返回有效轨迹，请到官网补查".into());
    }
    events.sort_by(|a, b| b.time.cmp(&a.time));
    row.error = None;
    row.sub_status = sea.vessel.clone();
    row.status = if let Some(first) = sea.containers.first() {
        if !first[2].is_empty() && sea.containers.iter().all(|c| c[2] == first[2]) {
            format!("{} 个柜 · {}", sea.containers.len(), first[2])
        } else {
            format!("{} 个柜 · 查看轨迹", sea.containers.len())
        }
    } else {
        "已查到航程摘要".into()
    };
    row.sea = Some(sea);
    Ok(Shipment { row, events })
}

async fn post_query(client: &Client, number: &str, query_type: &str) -> Result<Value, String> {
    let resp = client
        .post(URL)
        .json(&json!({ "inputValue": number, "type": query_type }))
        .send()
        .await
        .map_err(|_| "硕佳航运官网暂时无法连接，请稍后重试")?;
    if !resp.status().is_success() {
        return Err(format!(
            "硕佳航运官网返回 HTTP {}，请到官网核实",
            resp.status().as_u16()
        ));
    }
    resp.json()
        .await
        .map_err(|_| "硕佳航运官网返回异常，请在官网补查".into())
}

async fn lookup(client: &Client, number: &str) -> Result<Shipment, String> {
    if super::carriers::is_box(number) {
        let body = post_query(client, number, "cntrNum").await?;
        return parse(number, &body);
    }
    // 官网字段约定：bkgNo 为提单号，bkgNum 为订舱号。
    let body = post_query(client, number, "bkgNo").await?;
    match parse(number, &body) {
        Ok(s) => Ok(s),
        Err(first_err) => {
            if body["data"]["success"] == true && !body["data"]["ebCargoTrackingDTO"].is_null() {
                return Err(first_err);
            }
            let retry_body = post_query(client, number, "bkgNum").await?;
            parse(number, &retry_body).map_err(|_| first_err)
        }
    }
}

#[tauri::command]
pub async fn tracking_nnsl_query(number: String) -> Result<Shipment, String> {
    if !(6..=30).contains(&number.len()) || !number.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("请输入硕佳航运提单号、订舱号或柜号（6 至 30 位字母或数字）".into());
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| "无法初始化硕佳航运查询")?;
    tokio::time::timeout(Duration::from_secs(45), lookup(&client, &number))
        .await
        .map_err(|_| "硕佳航运查询超时，请稍后重试")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multicontainer_and_dedupes_latest() {
        let body = json!({
            "code": 200,
            "success": true,
            "data": {
                "success": true,
                "message": null,
                "ebCargoTrackingDTO": {
                    "bkgNum": "BK123",
                    "blNum": "NEWX12345678",
                    "obVoyCtrlSvvd": "NEWNEW POLAR 001W",
                    "firstPolEnnme": "SHANGHAI",
                    "lastPodEnnme": "ST. PETERSBURG",
                    "porEnnme": "SUZHOU",
                    "fndEnnme": "MOSCOW",
                    "depDate": "2026-12-01T10:00",
                    "dschgDt": "2026-12-26T16:30"
                },
                "ebCntrNumAndEqpEventLogDTOList": [
                    {
                        "ebNewCntrNumEventLogDTO": {
                            "containerNo": "NNSU1234567",
                            "sizeType": "40HC",
                            "place": "ST. PETERSBURG",
                            "time": "2026-12-26T16:30",
                            "status": "DISCHARGED",
                            "loadEmptyInd": "F"
                        },
                        "ebOldCntrNumEventLogDTOList": [
                            {
                                "containerNo": "NNSU1234567",
                                "sizeType": "40HC",
                                "place": "SHANGHAI",
                                "time": "2026-12-01T10:00",
                                "status": "LOADED",
                                "loadEmptyInd": "F"
                            },
                            {
                                "containerNo": "NNSU1234567",
                                "sizeType": "40HC",
                                "place": "ST. PETERSBURG",
                                "time": "2026-12-26T16:30",
                                "status": "DISCHARGED",
                                "loadEmptyInd": "F"
                            }
                        ]
                    },
                    {
                        "ebNewCntrNumEventLogDTO": {
                            "containerNo": "NNSU7654321",
                            "sizeType": "20GP",
                            "place": "SHANGHAI",
                            "time": "2026-12-01T10:00",
                            "status": "LOADED"
                        },
                        "ebOldCntrNumEventLogDTOList": []
                    }
                ]
            }
        });
        let s = parse("NEWX12345678", &body).unwrap();
        let sea = s.row.sea.as_ref().unwrap();
        assert_eq!(sea.bill, "NEWX12345678");
        assert_eq!(sea.containers.len(), 2);
        assert_eq!(s.events.len(), 3);
        assert_eq!(s.row.estimated_delivery, "卸船 2026-12-26 16:30");
        assert!(sea.notes.iter().any(|n| n.contains("收货地 SUZHOU")));
        assert!(sea.notes.iter().any(|n| n.contains("目的地 MOSCOW")));

        let by_box = parse("NNSU1234567", &body).unwrap();
        assert_eq!(by_box.row.sea.as_ref().unwrap().containers.len(), 1);
        assert_eq!(by_box.events.len(), 2);
    }

    #[test]
    fn handles_not_found_and_validation() {
        let body = json!({
            "code": 200,
            "success": true,
            "data": {"success": false, "message": "箱号不存在"}
        });
        let err = parse("NNSU1234567", &body).err().unwrap();
        assert!(err.contains("箱号不存在"));
    }

    #[tokio::test]
    #[ignore = "访问硕佳官网"]
    async fn live_nnsl_probe() {
        let err = tracking_nnsl_query("NNSU1234567".into())
            .await
            .err()
            .unwrap();
        assert!(err.contains("未查到匹配记录"), "unexpected error: {err}");
    }
}

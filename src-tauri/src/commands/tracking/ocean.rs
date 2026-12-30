//! COSCO and Maersk queries via Ocean Container Tracking. One dataset row per container.
use super::apify::Source;
use crate::models::tracking::{Event, SeaDetails, Shipment};
use serde_json::{json, Value};
use std::collections::HashSet;

fn reference(source: Source, n: &str) -> &str {
    if source == Source::Maersk {
        n.strip_prefix("MAEU").filter(|v| v.len() == 9).unwrap_or(n)
    } else {
        n.strip_prefix("COSU").unwrap_or(n)
    }
}

fn container(n: &str) -> bool {
    n.len() == 11
        && n.bytes().take(4).all(|b| b.is_ascii_uppercase())
        && n.bytes().skip(4).all(|b| b.is_ascii_digit())
}

pub(super) fn input(source: Source, numbers: &[String]) -> Result<Value, String> {
    let mut seen = HashSet::new();
    let mut ids = vec![];
    for n in numbers {
        let id = reference(source, n);
        let digits = id.bytes().all(|b| b.is_ascii_digit());
        match source {
            Source::Maersk if container(id) || (digits && id.len() == 9) => (),
            Source::Maersk => return Err("请输入马士基柜号或 9 位数字单号，可带 MAEU 前缀".into()),
            Source::Cosco if digits && id.len() == 10 => (),
            _ => return Err("中远提单应为 10 位数字，可带 COSU 前缀".into()),
        }
        if seen.insert(id) {
            ids.push(id);
        }
    }
    let carrier = if source == Source::Maersk {
        "maersk"
    } else {
        "cosco"
    };
    Ok(json!({"carrier":carrier,"trackingNumbers":ids}))
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("").trim()
}
fn time(v: &Value, key: &str) -> String {
    text(v, key).replace('T', " ")
}
fn status(s: &str) -> &str {
    match s {
        "CONTAINER DEPARTURE" => "已离港",
        "CONTAINER ARRIVAL" => "已到港",
        "LOAD" => "已装船",
        "DISCHARG" => "已卸船",
        "GATE-IN" => "已进场",
        "GATE-OUT" => "已出场",
        "RAIL_DEPARTURE" => "铁路发运",
        "ON-RAIL" => "已装火车",
        "OFF-RAIL" => "已卸火车",
        "CONTAINER RETURN" | "Empty Equipment Returned" => "已还空箱",
        "Loaded on vessel" => "已装船",
        "Vessel departure" => "已离港",
        "Vessel arrival" => "已到港",
        "Discharged from vessel" => "已卸船",
        _ => s,
    }
}

fn shipment(source: Source, number: &str, items: &[Value]) -> Shipment {
    let maersk = source == Source::Maersk;
    let key = reference(source, number);
    let carrier = if maersk { "Maersk" } else { "COSCO" };
    let mut events = vec![];
    let mut sea = SeaDetails::default();
    let mut row = super::empty_row(
        number,
        format!("{carrier} 未返回匹配的柜号，请核实单号或到官网补查"),
    );
    row.carrier = if maersk {
        "马士基 Maersk"
    } else {
        "中远海运 COSCO"
    }
    .into();
    let mut seen = HashSet::new();
    let mut ships = Vec::new();
    let mut arrivals = Vec::new();
    let mut legs = Vec::new();
    for item in items {
        if reference(source, text(item, "trackingNumber")) != key
            || !text(item, "carrier").eq_ignore_ascii_case(carrier)
        {
            continue;
        }
        let cn = text(item, "containerNumber");
        let valid = if maersk && container(key) {
            cn == key
        } else {
            let field = if maersk && text(item, "referenceType") == "booking" {
                "bookingNumber"
            } else {
                "billOfLading"
            };
            reference(source, text(item, field)) == key
        };
        if !valid || !container(cn) {
            sea.notes
                .push("部分结果缺少柜号或提单不符，请在官网核实".into());
            continue;
        }
        if !seen.insert(cn) {
            continue;
        }
        if sea.containers.is_empty() {
            if maersk {
                let destination = text(item, "destination");
                if !destination.is_empty() && destination != text(item, "portOfDischarge") {
                    sea.notes.push(format!("最终目的地 {destination}"));
                }
                if text(item, "referenceType") == "booking" {
                    sea.notes.push(format!("订舱号 {key}"));
                }
            }
            sea.loading = text(item, "portOfLoading").into();
            sea.discharge = text(item, "portOfDischarge").into();
        }
        let st = status(text(item, "status"));
        let date = time(item, "statusTime");
        let size = match text(item, "isoCode") {
            "45G1" => "40HQ".into(),
            "22G1" => "20GP".into(),
            "42G1" => "40GP".into(),
            _ => format!(
                "{}{}",
                text(item, "containerSize"),
                text(item, "containerType")
            ),
        };
        sea.containers
            .push([cn.into(), size, st.into(), date.clone()]);
        if row.latest_event_description.is_empty() || date > row.latest_event_time {
            row.latest_event_time = date;
            row.latest_event_location = text(item, "statusLocation").into();
            row.latest_event_description = format!("{cn} · {st}");
        }
        for (key, label) in [("eta", "预计到港"), ("ata", "实际到港")] {
            let date = time(item, key);
            if !date.is_empty() {
                let entry = format!("{label} {date}");
                if !arrivals.contains(&entry) {
                    arrivals.push(entry);
                }
            }
        }
        for e in item["events"].as_array().into_iter().flatten() {
            let name = text(e, "event");
            if name.is_empty() {
                continue;
            }
            let planned = e["isActual"] != true;
            let place = text(e, "location");
            let date = time(e, "time");
            let vessel = format!("{} {}", text(e, "vessel"), text(e, "voyage"))
                .trim()
                .to_string();
            if !vessel.is_empty()
                && matches!(
                    name,
                    "Vessel departure"
                        | "Vessel arrival"
                        | "CONTAINER DEPARTURE"
                        | "CONTAINER ARRIVAL"
                )
            {
                if !ships.contains(&vessel) {
                    ships.push(vessel.clone());
                }
                let action = if matches!(name, "Vessel departure" | "CONTAINER DEPARTURE") {
                    "离港"
                } else {
                    "到港"
                };
                let phase = if planned { "预计" } else { "实际" };
                let line = format!("{vessel} · {place} · {phase}{action} {date}");
                if !legs.contains(&line) {
                    legs.push(line);
                }
            }
            events.push(Event {
                time: date,
                place: place.into(),
                description: format!("{cn} · {}", if planned { name } else { status(name) }),
                planned,
            });
        }
    }
    if !sea.containers.is_empty() {
        row.error = None;
        let first = &sea.containers[0][2];
        row.status = if !first.is_empty() && sea.containers.iter().all(|c| c[2] == *first) {
            format!("{} 个柜 · {first}", sea.containers.len())
        } else {
            format!("{} 个柜 · 请查看各柜状态", sea.containers.len())
        };
        events.sort_by(|a, b| b.time.cmp(&a.time));
        sea.voyages = legs;
        sea.vessel = ships.join(" / ");
        row.sub_status = sea.vessel.clone();
        row.estimated_delivery = arrivals.join(" · ");
        // At the current Free rate the $0.50 ceiling covers 63 Maersk or 68 COSCO rows.
        if items.len() >= (if maersk { 63 } else { 68 }) {
            sea.notes
                .push("本批可能触及费用上限，请在官网核对柜数".into());
        }
        row.sea = Some(sea);
    }
    Shipment { row, events }
}

pub(super) fn assemble(source: Source, numbers: &[String], items: &[Value]) -> Vec<Shipment> {
    numbers.iter().map(|n| shipment(source, n, items)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deduplicates_bills_without_limiting_container_count() {
        let v = input(
            Source::Cosco,
            &["COSU1234567890".into(), "1234567890".into()],
        )
        .unwrap();
        assert_eq!(
            v,
            json!({"carrier":"cosco","trackingNumbers":["1234567890"]})
        );
        assert!(input(Source::Cosco, &["CSNU1608166".into()]).is_err());
    }
    #[test]
    fn matches_multiple_containers_and_rejects_other_bills() {
        let a = json!({"carrier":"COSCO","trackingNumber":"1234567890","billOfLading":"1234567890","containerNumber":"OOCU1234567","status":"Empty Equipment Returned","events":[{"event":"Vessel arrival","isActual":false}]});
        let mut b = a.clone();
        b["containerNumber"] = json!("TRHU1234567");
        b["status"] = json!("Loaded on vessel");
        let mut wrong = b.clone();
        wrong["billOfLading"] = json!("0000000000");
        let v = assemble(
            Source::Cosco,
            &["COSU1234567890".into(), "0000000000".into()],
            &[wrong, a.clone(), b, a],
        );
        assert_eq!(v[0].row.sea.as_ref().unwrap().containers.len(), 2);
        assert!(v[0].events[0].planned);
        assert!(!v[0].row.status.contains("已还空箱"));
        assert!(v[1].row.error.is_some());
    }
    #[test]
    #[ignore]
    fn replay_dataset() {
        let dir = std::env::temp_dir();
        let items: Vec<Value> =
            serde_json::from_slice(&std::fs::read(dir.join("lt-cc-replay.json")).unwrap()).unwrap();
        let result = shipment(Source::Cosco, "COSU6463241560", &items);
        assert_eq!(result.events.len(), 18);
        assert_eq!(result.row.sea.as_ref().unwrap().containers.len(), 2);
        assert_eq!(result.row.latest_event_time, "2026-10-13 10:19");
        std::fs::write(
            dir.join("lt-cc-render.json"),
            serde_json::to_vec(&result).unwrap(),
        )
        .unwrap();
        super::super::excel::export_results(
            &[result.row],
            dir.join("lt-cc-check.xlsx").to_str().unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn maersk_references() {
        let ids = [
            "MAEU268875537".into(),
            "MSKU0877696".into(),
            "268875537".into(),
        ];
        assert_eq!(
            input(Source::Maersk, &ids).unwrap(),
            json!({"carrier":"maersk","trackingNumbers":["268875537","MSKU0877696"]})
        );
        let item = json!({"carrier":"Maersk","trackingNumber":"268875537","referenceType":"booking","bookingNumber":"268875537","containerNumber":"BSIU3485010","status":"CONTAINER RETURN"});
        let mut wrong = item.clone();
        wrong["bookingNumber"] = json!("123456789");
        assert!(shipment(Source::Maersk, &ids[0], &[wrong])
            .row
            .error
            .is_some());
        assert!(shipment(Source::Maersk, &ids[0], &[item])
            .row
            .status
            .contains("已还空箱"));
    }
    #[test]
    #[ignore]
    fn replay_maersk() {
        let dir = std::env::temp_dir();
        let items: Vec<Value> =
            serde_json::from_slice(&std::fs::read(dir.join("lt-ms-replay.json")).unwrap()).unwrap();
        let v = assemble(
            Source::Maersk,
            &["MSKU0877696".into(), "MAEU268875537".into()],
            &items,
        );
        assert_eq!(v[0].events.len(), 18);
        assert_eq!(v[1].events.len(), 24);
        assert_eq!(v[1].row.sea.as_ref().unwrap().containers.len(), 2);
        assert!(v[1].row.sub_status.contains("MAERSK BULAN 616S"));
        assert_eq!(v[0].row.latest_event_time, "2026-07-20 14:27");
        std::fs::write(
            dir.join("lt-ms-render.json"),
            serde_json::to_vec(&v).unwrap(),
        )
        .unwrap();
    }
}

//! CMA CGM: one row per container, including multiple rows for a single B/L.
use super::apify::{field, Source};
use crate::models::tracking::{Event, SeaDetails, Shipment};
use chrono::DateTime;
use serde_json::{json, Value};
use std::collections::HashSet;

fn reference(source: Source, n: &str) -> &str {
    let prefixes: &[&str] = match source {
        Source::Anl => &["ANNU", "ANLU", "CMDU"],
        Source::Cnc => &["CNCU", "CMDU"],
        Source::Apl => &["APLU", "APZU", "CMDU"],
        _ => &["CMDU"],
    };
    for prefix in prefixes {
        if let Some(rest) = n.strip_prefix(prefix).filter(|s| s.len() >= 9) {
            return rest;
        }
    }
    n
}

fn container(n: &str) -> bool {
    n.len() == 11
        && n.bytes().take(4).all(|c| c.is_ascii_uppercase())
        && n.bytes().skip(4).all(|c| c.is_ascii_digit())
}

pub(super) fn input(source: Source, numbers: &[String]) -> Result<Value, String> {
    let mut ids = vec![];
    for n in numbers {
        let id = reference(source, n);
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.len() > 10 || ids.is_empty() {
        return Err(match source {
            Source::Anl => "澳洲航运每批支持 1 至 10 个单号".into(),
            Source::Cnc => "正利航运每批支持 1 至 10 个单号".into(),
            Source::Apl => "美国总统每批支持 1 至 10 个单号".into(),
            _ => "达飞每批支持 1 至 10 个单号".into(),
        });
    }
    Ok(json!({"trackingNumbers":ids}))
}

fn label(s: &str) -> &str {
    match s {
        "Gate out to Consignee" => "收货人提柜",
        "Vessel Arrival" => "船舶到港",
        "Vessel Departure" => "船舶离港",
        "Container Empty Returned" => "已还空箱",
        "Loaded on board" => "装船",
        "Discharged" => "卸船",
        "Discharged in transhipment" => "中转卸船",
        "Gate in at Port terminal" => "进港",
        "Empty Picked-up at Depot" => "提取空箱",
        "Received for export transfer" => "出口转运收货",
        "Container in transit for export" => "出口转运中",
        "Train Arrival" => "列车到达",
        "Train Departure" => "列车发车",
        "Barge Departure" => "驳船离港",
        "Barge Arrival" => "驳船到港",
        _ => s,
    }
}
fn time(s: &str) -> String {
    DateTime::parse_from_rfc3339(s)
        .map(|v| v.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|_| s.replace('T', " "))
}
fn add(list: &mut Vec<String>, v: String) {
    if !v.is_empty() && !list.contains(&v) {
        list.push(v)
    }
}

fn shipment(source: Source, n: &str, items: &[Value]) -> Shipment {
    let id = reference(source, n);
    let (carrier_name, not_found) = match source {
        Source::Anl => (
            "澳洲航运 ANL",
            "澳洲航运未返回匹配轨迹，请核对单号或到官网补查",
        ),
        Source::Cnc => (
            "正利航运 CNC",
            "正利航运未返回匹配轨迹，请核对单号或到官网补查",
        ),
        Source::Apl => (
            "美国总统 APL",
            "美国总统未返回匹配轨迹，请核对单号或到官网补查",
        ),
        _ => ("达飞 CMA CGM", "达飞未返回匹配轨迹，请核对单号或到官网补查"),
    };
    let mut row = super::empty_row(n, not_found.into());
    row.carrier = carrier_name.into();
    let mut sea = SeaDetails::default();
    let mut ships = vec![];
    let mut timeline = vec![];
    let mut latest = None;
    let mut arrivals = vec![];
    let mut seen = HashSet::new();
    for x in items {
        if reference(source, &field(x, "trackingNumber")) != id
            || !matches!(
                field(x, "carrier").to_ascii_lowercase().as_str(),
                "cma" | "anl" | "cnc" | "apl"
            )
        {
            continue;
        }
        let cn = field(x, "containerNumber");
        if !container(&cn) || (container(id) && cn != id) || !seen.insert(cn.clone()) {
            continue;
        }
        let loading = field(x, "portOfLoading");
        let discharge = field(x, "portOfDischarge");
        if sea.loading.is_empty() {
            sea.loading = loading.clone()
        }
        if sea.discharge.is_empty() {
            sea.discharge = discharge.clone()
        }
        if !container(id) {
            sea.bill = id.to_owned()
        } else {
            sea.bill = field(x, "billOfLading")
        }
        if loading.is_empty() || discharge.is_empty() {
            sea.notes
                .push(format!("{cn} 缺少港口信息，轨迹可能不完整，建议单柜补查。"));
        }
        for port in x["transshipments"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            add(&mut sea.transfers, port.to_string());
        }
        let status = label(&field(x, "latestStatus")).to_owned();
        let date = field(x, "latestDate");
        let stamp = DateTime::parse_from_rfc3339(&date).ok();
        if sea.containers.is_empty() || stamp > latest {
            latest = stamp;
            row.latest_event_description = format!("{cn} · {status}");
            row.latest_event_time = time(&date);
            row.latest_event_location = field(x, "latestLocation");
        }
        sea.containers
            .push([cn.clone(), field(x, "containerType"), status, time(&date)]);
        let mut arrival = None;
        let events = x["events"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        // The feed can contain both planned and actual versions of a port call.
        let key = |e: &Value| {
            (
                field(e, "description"),
                field(e, "location"),
                field(e, "vessel"),
                field(e, "voyage"),
            )
        };
        let actual: HashSet<_> = events
            .iter()
            .filter(|e| e["isActual"] == true)
            .map(key)
            .collect();
        let mut emitted = HashSet::new();
        for e in events {
            let (action, place, vessel, voyage) = key(e);
            let planned = e["isActual"] != true;
            let date = field(e, "date");
            if action.is_empty()
                || (planned && actual.contains(&key(e)))
                || !emitted.insert((key(e), date.clone(), planned))
            {
                continue;
            }
            let local = time(&date);
            let ship = format!("{vessel} {voyage}").trim().to_string();
            if action == "Discharged in transhipment" {
                add(&mut sea.transfers, place.clone())
            }
            if action == "Vessel Arrival" && place == discharge && !place.is_empty() && !planned {
                arrival = Some(format!("实际到港 {local}"))
            }
            if matches!(action.as_str(), "Vessel Departure" | "Vessel Arrival") {
                add(&mut ships, ship.clone());
                let phase = if planned { "预计" } else { "实际" };
                add(
                    &mut sea.voyages,
                    format!("{ship} · {place} · {phase}{} {local}", label(&action)),
                );
            }
            let desc = format!("{cn} · {} {ship}", label(&action))
                .trim_end()
                .to_string();
            timeline.push((
                DateTime::parse_from_rfc3339(&date).ok(),
                Event {
                    time: local,
                    place,
                    description: desc,
                    planned,
                },
            ));
        }
        if let Some(a) = arrival {
            add(&mut arrivals, a)
        } else if !field(x, "eta").is_empty() {
            add(
                &mut arrivals,
                format!("预计到港 {}", time(&field(x, "eta"))),
            )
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
        sea.vessel = ships.join(" / ");
        row.sub_status = sea.vessel.clone();
        row.estimated_delivery = arrivals.join(" · ");
        row.sea = Some(sea);
    }
    timeline.sort_by(|a, b| b.0.cmp(&a.0));
    Shipment {
        row,
        events: timeline.into_iter().map(|(_, e)| e).collect(),
    }
}
pub(super) fn assemble(source: Source, numbers: &[String], items: &[Value]) -> Vec<Shipment> {
    numbers.iter().map(|n| shipment(source, n, items)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aliases_and_limits() {
        assert_eq!(
            input(Source::Cma, &["CMDUSHZ8701864".into(), "SHZ8701864".into()]).unwrap(),
            json!({"trackingNumbers":["SHZ8701864"]})
        );
        assert!(input(
            Source::Cma,
            &(0..11).map(|i| format!("SHZ100000{i}")).collect::<Vec<_>>()
        )
        .is_err());
    }
    #[test]
    fn anl_aliases_and_carrier_label() {
        assert_eq!(
            input(
                Source::Anl,
                &[
                    "ANNUSYD0123456".into(),
                    "SYD0123456".into(),
                    "ANNU1234567".into()
                ]
            )
            .unwrap(),
            json!({"trackingNumbers":["SYD0123456","ANNU1234567"]})
        );
        let box_item = json!({
            "carrier": "cma",
            "trackingNumber": "ANNU1234567",
            "containerNumber": "ANNU1234567",
            "portOfLoading": "SHANGHAI",
            "portOfDischarge": "SYDNEY",
            "events": [{"description": "Vessel Arrival", "location": "SYDNEY", "isActual": true, "date": "2026-12-26T02:00:00Z"}]
        });
        let box_shipment = shipment(Source::Anl, "ANNU1234567", &[box_item]);
        assert!(box_shipment.row.error.is_none());
        assert_eq!(box_shipment.row.carrier, "澳洲航运 ANL");
        assert_eq!(box_shipment.events.len(), 1);

        let bl_item = json!({
            "carrier": "cma",
            "trackingNumber": "SYD0123456",
            "containerNumber": "ANNU1234567",
            "portOfLoading": "SHANGHAI",
            "portOfDischarge": "SYDNEY",
            "events": [{"description": "Vessel Departure", "location": "SHANGHAI", "isActual": true, "date": "2026-12-10T02:00:00Z"}]
        });
        let bl_shipment = shipment(Source::Anl, "ANNUSYD0123456", &[bl_item]);
        assert!(bl_shipment.row.error.is_none());
        assert_eq!(bl_shipment.row.carrier, "澳洲航运 ANL");
        assert_eq!(bl_shipment.row.sea.as_ref().unwrap().bill, "SYD0123456");
    }
    #[test]
    fn cnc_and_apl_aliases_and_labels() {
        assert_eq!(
            input(
                Source::Cnc,
                &[
                    "CNCUSHA0123456".into(),
                    "SHA0123456".into(),
                    "CNCU1234567".into()
                ]
            )
            .unwrap(),
            json!({"trackingNumbers":["SHA0123456","CNCU1234567"]})
        );
        assert_eq!(
            input(
                Source::Apl,
                &[
                    "APLU1234567890".into(),
                    "1234567890".into(),
                    "APLU1234567".into(),
                    "APZU1234567".into()
                ]
            )
            .unwrap(),
            json!({"trackingNumbers":["1234567890","APLU1234567","APZU1234567"]})
        );
        let cnc_item = json!({
            "carrier": "cnc",
            "trackingNumber": "CNCU1234567",
            "containerNumber": "CNCU1234567",
            "portOfLoading": "SHANGHAI",
            "portOfDischarge": "HO CHI MINH",
            "events": [{"description": "Vessel Arrival", "location": "HO CHI MINH", "isActual": true, "date": "2026-12-26T02:00:00Z"}]
        });
        let cnc_s = shipment(Source::Cnc, "CNCU1234567", &[cnc_item]);
        assert!(cnc_s.row.error.is_none());
        assert_eq!(cnc_s.row.carrier, "正利航运 CNC");

        let apl_item = json!({
            "carrier": "apl",
            "trackingNumber": "1234567890",
            "containerNumber": "APZU1234567",
            "portOfLoading": "YANTIAN",
            "portOfDischarge": "LOS ANGELES",
            "events": [{"description": "Vessel Departure", "location": "YANTIAN", "isActual": true, "date": "2026-12-10T02:00:00Z"}]
        });
        let apl_s = shipment(Source::Apl, "APLU1234567890", &[apl_item]);
        assert!(apl_s.row.error.is_none());
        assert_eq!(apl_s.row.carrier, "美国总统 APL");
        assert_eq!(apl_s.row.sea.as_ref().unwrap().bill, "1234567890");
    }
    #[test]
    fn actual_replaces_plan_and_boxes_stay_separate() {
        let mut x = json!({"carrier":"cma","trackingNumber":"SHZ8701864","containerNumber":"ECMU4717960","portOfDischarge":"NY","events":[{"description":"Vessel Arrival","location":"NY","isActual":false,"date":"2026-12-25T01:00:00Z"},{"description":"Vessel Arrival","location":"NY","isActual":true,"date":"2026-12-26T02:00:00Z"}]});
        let mut y = x.clone();
        y["containerNumber"] = json!("TCNU3315603");
        let s = shipment(Source::Cma, "CMDUSHZ8701864", &[x.clone(), y.clone(), y]);
        assert_eq!(s.events.len(), 2);
        assert!(s.events.iter().all(|e| !e.planned));
        assert_eq!(s.row.estimated_delivery, "实际到港 2026-12-26 02:00");
        x["trackingNumber"] = json!("TCNU3315603");
        assert!(shipment(Source::Cma, "TCNU3315603", &[x]).row.error.is_some());
    }
    #[test]
    #[ignore]
    fn replay_cma() {
        let d = std::env::temp_dir();
        let items: Vec<Value> =
            serde_json::from_slice(&std::fs::read(d.join("lt-cma-batch.json")).unwrap()).unwrap();
        let ids = [
            "CMDUSHZ8701864",
            "SGN3521430",
            "HBG2264607",
            "CEI0351321",
            "TCNU3315603",
            "ECMU4717960",
            "CGMU5551971",
            "BEAU2198145",
            "SEKU5935556",
        ]
        .map(String::from);
        let v = assemble(Source::Cma, &ids, &items);
        assert!(v.iter().all(|s| s.row.error.is_none()));
        let sea = v[1].row.sea.as_ref().unwrap();
        assert_eq!(sea.containers.len(), 2);
        assert!(sea.transfers.contains(&"BUSAN, KOREA".into()));
        assert!(sea.notes[0].contains("TCNU3315603"));
        assert!(
            v[4].events.len()
                > v[1]
                    .events
                    .iter()
                    .filter(|e| e.description.starts_with("TCNU"))
                    .count()
        );
        std::fs::write(
            d.join("lt-cma-render.json"),
            serde_json::to_vec(&v).unwrap(),
        )
        .unwrap();
        super::super::excel::export_results(
            &v.into_iter().map(|s| s.row).collect::<Vec<_>>(),
            d.join("lt-cma-check.xlsx").to_str().unwrap(),
        )
        .unwrap();
    }
}

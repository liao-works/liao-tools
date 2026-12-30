use super::apify::field;
use crate::models::tracking::{Event, SeaDetails, Shipment};
use chrono::DateTime;
use serde_json::Value;

// Free accounts: two runs total, including at most one automated run per rolling day.
pub(super) fn available_at(history: &Value, now: i64) -> Result<Option<i64>, String> {
    let err = "无法核实 HPL 运行记录，未提交查询";
    let mut until = None;
    let mut recent = vec![];
    for r in history["data"]["items"].as_array().ok_or(err)? {
        let start = DateTime::parse_from_rfc3339(&field(r, "startedAt")).map_err(|_| err)?;
        let end = start.timestamp_millis() + 86_400_000;
        if end <= now {
            continue;
        }
        recent.push(end);
        if !matches!(field(&r["meta"], "origin").as_str(), "WEB" | "CONSOLE") {
            until = until.max(Some(end));
        }
    }
    recent.sort_unstable_by(|a, b| b.cmp(a));
    Ok(until.max(recent.get(1).copied()))
}

fn label(code: &str) -> &str {
    match code {
        "GOMT" => "提取空箱",
        "GIMT" => "归还空箱",
        "GIFU" => "重柜进场",
        "GOFU" => "重柜出场",
        "LOFU" => "重柜装载",
        "DIFU" => "重柜卸载",
        "DEPA" => "离港",
        "ARRI" => "到港",
        _ => code,
    }
}
fn add(v: &mut Vec<String>, s: String) {
    if !s.is_empty() && !v.contains(&s) {
        v.push(s)
    }
}
fn shipment(n: &str, items: &[Value]) -> Shipment {
    let mut row = super::empty_row(n, "HPL 没有返回匹配轨迹，请核对单号或到官网补查".into());
    row.carrier = "赫伯罗特 HPL".into();
    let mut sea = SeaDetails::default();
    let mut events = vec![];
    let mut ships = vec![];
    let mut arrivals = vec![];
    let by_box = n.len() == 11 && n.bytes().skip(4).all(|b| b.is_ascii_digit());
    if !by_box && n.starts_with("HLCU") {
        sea.bill = n.into()
    }
    for c in items
        .iter()
        .filter(|x| field(x, "tracking_number").eq_ignore_ascii_case(n))
        .flat_map(|x| x["containers"].as_array().into_iter().flatten())
    {
        let cn = field(c, "containerNumber");
        if cn.len() != 11
            || !cn.bytes().take(4).all(|v| v.is_ascii_alphabetic())
            || !cn.bytes().skip(4).all(|v| v.is_ascii_digit())
            || (by_box && !cn.eq_ignore_ascii_case(n))
            || sea.containers.iter().any(|v| v[0] == cn)
        {
            continue;
        }
        let mut size = String::new();
        let mut last = String::new();
        let mut status = String::new();
        let mut arrival = None;
        let mut discharge = String::new();
        let mut moves = c["events"]
            .as_array()
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        moves.sort_by_cached_key(|e| (field(e, "eventDate"), field(e, "eventTime")));
        for e in moves {
            let event_box = field(e, "containerNumber");
            if !event_box.is_empty() && event_box != cn {
                continue;
            }
            let code = field(e, "eventCode");
            if code.is_empty() {
                continue;
            }
            let date = format!("{} {}", field(e, "eventDate"), field(e, "eventTime"))
                .trim()
                .to_string();
            let place = field(e, "eventLocation");
            let planned = !field(e, "eventClassifierCode").eq_ignore_ascii_case("actual");
            let transport = field(e, "eventTransport");
            let voyage = field(e, "eventVoyageNo");
            let mode = match transport.as_str() {
                "Rail" => "铁路",
                "Truck" => "卡车",
                "Barge" => "驳船",
                _ => transport.as_str(),
            };
            let vessel = format!("{mode} {voyage}").trim().to_string();
            let action = match (code.as_str(), voyage.is_empty()) {
                ("LOFU", false) => "装船",
                ("DIFU", false) => "卸船",
                _ => label(&code),
            };
            if size.is_empty() {
                size = field(e, "containerType")
            }
            if !voyage.is_empty() {
                add(&mut ships, vessel.clone());
                if sea.loading.is_empty() && matches!(code.as_str(), "LOFU" | "DEPA") {
                    sea.loading = place.clone()
                }
                if matches!(code.as_str(), "DEPA" | "ARRI") {
                    let phase = if planned { "预计" } else { "实际" };
                    add(
                        &mut sea.voyages,
                        format!("{vessel} · {place} · {phase}{action} {date}"),
                    );
                    if code == "ARRI" {
                        if !discharge.is_empty() && discharge != place {
                            add(&mut sea.transfers, discharge.clone());
                        }
                        discharge = place.clone();
                        arrival = Some(format!("{phase}到港 {date}"));
                    }
                }
            }
            let description = format!("{cn} · {action} {vessel}").trim_end().to_string();
            if !planned && date >= last {
                status = action.into();
                last = date.clone();
                if date >= row.latest_event_time {
                    row.latest_event_time = date.clone();
                    row.latest_event_location = place.clone();
                    row.latest_event_description = description.clone();
                }
            }
            events.push(Event {
                time: date,
                place,
                description,
                planned,
            });
        }
        if sea.discharge.is_empty() {
            sea.discharge = discharge;
        }
        if let Some(v) = arrival {
            add(&mut arrivals, v)
        }
        for (key, name) in [("tareKg", "自重"), ("maxPayloadKg", "最大载重")] {
            if let Some(v) = c[key].as_f64() {
                if !size.is_empty() {
                    size.push_str(" · ")
                }
                size.push_str(&format!("{name} {v} kg"))
            }
        }
        sea.containers.push([cn, size, status, last]);
    }
    if !events.is_empty() {
        row.error = None;
        let first = &sea.containers[0][2];
        row.status = if !first.is_empty() && sea.containers.iter().all(|c| c[2] == *first) {
            format!("{} 个柜 · {first}", sea.containers.len())
        } else {
            format!("{} 个柜 · 请查看各柜轨迹", sea.containers.len())
        };
        events.sort_by(|a, b| b.time.cmp(&a.time));
        sea.vessel = ships.join(" / ");
        row.sub_status = sea.vessel.clone();
        row.estimated_delivery = arrivals.join(" · ");
        row.sea = Some(sea);
    }
    Shipment { row, events }
}
pub(super) fn assemble(numbers: &[String], data: &[Value]) -> Vec<Shipment> {
    numbers.iter().map(|n| shipment(n, data)).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn rolling_limit() {
        let mut r = json!({"data":{"items":[{"startedAt":"1970-01-01T01:00:00Z","meta":{"origin":"API"}}]}});
        assert_eq!(available_at(&r, 7200000).unwrap(), Some(90000000));
        assert_eq!(available_at(&r, 90000000).unwrap(), None);
        r["data"]["items"][0]["meta"]["origin"] = json!("WEB");
        assert_eq!(available_at(&r, 7200000).unwrap(), None);
        r["data"]["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({"startedAt":"1970-01-01T00:00:00Z","meta":{"origin":"WEB"}}));
        assert_eq!(available_at(&r, 7200000).unwrap(), Some(86400000));
    }
    #[test]
    fn planned_not_latest() {
        let c = json!({"tracking_number":"HLCU12345678","containers":[{"containerNumber":"UACU4745560","events":[{"eventCode":"GOMT","eventDate":"2026-11-01","eventClassifierCode":"Actual"},{"eventCode":"ARRI","eventClassifierCode":"Planned","eventDate":"2026-12-02","eventVoyageNo":"6145"}]},{"containerNumber":"HLXU8026066","events":[{"eventCode":"GOFU","eventDate":"2026-11-02","eventClassifierCode":"Actual"}]}]});
        let s = shipment("HLCU12345678", &[c]);
        assert_eq!(s.row.latest_event_time, "2026-11-02");
        assert_eq!(s.row.sea.unwrap().containers.len(), 2);
        assert!(s.events[0].planned);
    }
    #[test]
    #[ignore]
    fn replay_hpl() {
        let dir = std::env::temp_dir();
        let items: Vec<Value> =
            serde_json::from_slice(&std::fs::read(dir.join("lt-hpl-replay.json")).unwrap())
                .unwrap();
        let v = assemble(&["HLCUBO1261115089".into(), "UACU4745560".into()], &items);
        for s in &v {
            assert_eq!(s.events.len(), 10);
            assert_eq!(s.row.latest_event_time, "2026-12-24 07:40");
            assert_eq!(s.row.estimated_delivery, "实际到港 2026-12-17 11:40");
            let sea = s.row.sea.as_ref().unwrap();
            assert_eq!(sea.vessel, "NEW YORK EXPRESS 6145");
            assert!(sea.containers[0][1].contains("29480 kg"));
        }
        std::fs::write(
            dir.join("lt-hpl-render.json"),
            serde_json::to_vec(&v).unwrap(),
        )
        .unwrap();
        super::super::excel::export_results(
            &v.into_iter().map(|s| s.row).collect::<Vec<_>>(),
            dir.join("lt-hpl-check.xlsx").to_str().unwrap(),
        )
        .unwrap();
    }
}

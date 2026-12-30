//! MSC returns a single timeline alongside a list of container summaries.
use super::apify::field;
use crate::models::tracking::{Event, SeaDetails, Shipment, TrackingRow};
use serde_json::Value;

fn label(s: &str) -> &str {
    match s {
        "Empty received at CY" => "已还空箱",
        "Empty to Shipper" => "提取空箱",
        "Export received at CY" => "出口重柜进场",
        "Export Loaded on Vessel" => "起运港装船",
        "Full Transshipment Discharged" => "中转卸船",
        "Full Transshipment Positioned In" => "中转移入",
        "Full Transshipment Positioned Out" => "中转移出",
        "Full Transshipment Loaded" => "中转装船",
        "Import Discharged from Vessel" => "目的港卸船",
        "Import to consignee" => "收货人提货",
        _ => s,
    }
}

pub(super) fn details(mut row: TrackingRow, item: &Value) -> Shipment {
    let mut sea = SeaDetails {
        bill: field(item, "billOfLadingNumber"),
        loading: field(item, "originPort"),
        discharge: field(item, "destinationPort"),
        transfers: item["transshipmentPorts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        ..Default::default()
    };
    let cn = field(item, "containerNumber");
    let by_box = item["numberType"] == "container";
    if (by_box && !cn.is_empty() && !cn.eq_ignore_ascii_case(&row.number))
        || (item["numberType"] == "bill_of_lading"
            && !sea.bill.is_empty()
            && !sea.bill.eq_ignore_ascii_case(&row.number))
    {
        return Shipment {
            row: super::empty_row(&row.number, "MSC 返回的单号不符，请到官网核实".into()),
            events: vec![],
        };
    }
    row.status = label(&row.status).into();
    row.latest_event_description = row.status.clone();
    if !field(item, "eta").is_empty() {
        row.estimated_delivery = format!("预计到港 {}", field(item, "eta"));
    }
    let mut events = vec![];
    let mut ships = vec![];
    for e in item["events"].as_array().into_iter().flatten() {
        let name = field(e, "description");
        if name.is_empty() {
            continue;
        }
        let vessel = format!("{} {}", field(e, "vessel"), field(e, "voyage"))
            .trim()
            .to_string();
        let time = field(e, "date");
        let place = field(e, "location");
        let planned = e["isActual"] == false;
        let action = label(&name);
        let mut description = action.to_owned();
        if !vessel.is_empty() {
            ships.push(vessel.clone());
            description = format!("{action} · {vessel}");
            let phase = if planned { "预计" } else { "" };
            sea.voyages
                .push(format!("{time} · {place} · {phase}{description}"));
        }
        events.push(Event {
            time,
            place,
            description,
            planned,
        });
    }
    // The actor returns newest first, including same-day moves.
    sea.voyages.reverse();
    ships.reverse();
    ships.dedup();
    sea.vessel = if ships.is_empty() {
        row.sub_status.clone()
    } else {
        ships.join(" / ")
    };
    for c in item["containers"].as_array().into_iter().flatten() {
        let code = field(c, "containerNumber");
        if code.is_empty() || sea.containers.iter().any(|v| v[0] == code) {
            continue;
        }
        let mut info = field(c, "latestMove");
        if c["delivered"] == true {
            info = format!("已交付 {info}");
        }
        let eta = field(c, "eta");
        if !eta.is_empty() {
            info.push_str(&format!(" 预计到港 {eta}"));
        }
        let (status, date) = if code == cn && by_box {
            (row.status.clone(), row.latest_event_time.clone())
        } else {
            (info, String::new())
        };
        sea.containers
            .push([code, field(c, "containerType"), status, date]);
    }
    if sea.containers.is_empty() && !cn.is_empty() {
        sea.containers.push([
            cn.clone(),
            field(item, "containerType"),
            row.status.clone(),
            row.latest_event_time.clone(),
        ]);
    }
    if sea.containers.len() > 1 {
        let scope = if cn.is_empty() {
            "接口未标明轨迹所属柜号".into()
        } else {
            format!("下方轨迹对应 {cn}")
        };
        sea.notes.push(format!("{scope}，其他柜请按柜号单独查询。"));
        row.status = format!("{} 个柜 · 请查看各柜状态", sea.containers.len());
    }
    if row.status.is_empty() && events.is_empty() && sea.containers.is_empty() {
        row.error = Some("MSC 暂无轨迹，请到官网核实".into());
    }
    row.sea = Some(sea);
    Shipment { row, events }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn separate_container_summaries_from_timeline() {
        let data = json!({"numberType":"bill_of_lading","billOfLadingNumber":"MEDU12345678","containers":[{"containerNumber":"MSCU1234567"},{"containerNumber":"MSCU3333333","latestMove":"Busan"}],"events":[{"description":"Import Discharged from Vessel","isActual":false}]});
        let s = details(
            super::super::empty_row("MEDU12345678", String::new()),
            &data,
        );
        let sea = s.row.sea.unwrap();
        assert_eq!(sea.containers.len(), 2);
        assert_eq!(sea.containers[1][2], "Busan");
        assert_eq!(s.events.len(), 1);
        assert!(s.events[0].planned);
        assert!(!sea.notes.is_empty());
        assert!(details(
            super::super::empty_row("MEDU99999999", String::new()),
            &data
        )
        .row
        .sea
        .is_none());
    }
}

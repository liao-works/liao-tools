//! Dedicated carrier datasets. Only match explicit references.
use super::apify::{field as f, Source};
use crate::models::tracking::{Event, SeaDetails, Shipment, TrackingRow};
use serde_json::Value;

fn list(x: &Value) -> &[Value] {
    x.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn id(s: &str) -> String {
    s.replace(['-', ' '], "").to_uppercase()
}
pub(super) fn is_box(s: &str) -> bool {
    s.len() == 11
        && s.bytes().take(4).all(|b| b.is_ascii_uppercase())
        && s.bytes().skip(4).all(|b| b.is_ascii_digit())
}
fn time(s: &str) -> String {
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s) {
        return t.format("%Y-%m-%d %H:%M %:z").to_string();
    }
    s.replace('T', " ")
}
fn add(items: &mut Vec<String>, s: String) {
    if !s.is_empty() && !items.contains(&s) {
        items.push(s)
    }
}
pub(super) fn movement_label(s: &str) -> String {
    let text = match s {
        "Empty Container Release to Shipper" => "提取空箱",
        "Gate In to Outbound Terminal" => "重柜进港",
        "Empty Container Returned from Customer" => "已还空箱",
        "Arrival" => "到港",
        "Departure" => "离港",
        "Arrival(T/S)" => "中转到港",
        "Departure(T/S)" => "中转离港",
        _ if s.starts_with("Gate Out from Inbound Terminal") => "提柜出场",
        _ if s.starts_with("Pickup (") => return s.replacen("Pickup", "提柜", 1),
        _ if s.starts_with("Return (") => return s.replacen("Return", "还柜", 1),
        _ if s.ends_with("POD Berthing Destination") => "目的港靠泊",
        _ if s.ends_with("T/S Berthing Destination") => "中转港靠泊",
        _ if s.ends_with("Departure from Port of Loading") => "起运港离港",
        _ if s.ends_with("Arrival at Port of Discharging") => "目的港到港",
        _ if s.ends_with("Arrival at Transhipment Port") => "中转港到港",
        _ if s.ends_with("Depature from Transhipment Port")
            || s.ends_with("Departure from Transhipment Port") =>
        {
            "中转港离港"
        }
        _ if s.starts_with("Loaded on '") => "装船",
        _ if s.starts_with("Unloaded from '") => "卸船",
        _ => return s.into(),
    };
    if let Some(ship) = s.split(char::from(39)).nth(1) {
        format!("{text} · {ship}")
    } else {
        text.into()
    }
}
fn label(s: &str) -> &str {
    match s {
        "Vessel Discharged at POD" => "目的港卸船",
        "Vessel Arrival at POD" => "目的港到港",
        "Vessel Berthing at POD" => "目的港靠泊",
        "Vessel Departure from T/S Port" => "中转港离港",
        "Vessel Loading at T/S Port" => "中转装船",
        "Vessel Discharged at T/S Port" => "中转卸船",
        "Vessel Berthing at T/S Port" => "中转靠泊",
        "Vessel Arrival at T/S Port" => "中转到港",
        "Vessel Departure from POL" => "起运港离港",
        "Vessel Loading at POL" => "起运港装船",
        "Export Truck Gate In to Terminal" => "重柜进港",
        "Export Empty Container Released" => "提取空箱",
        "O/B Empty Container Released" | "EMPTY RELEASED TO SHIPPER" | "OUTBOUND PICKUP" => {
            "提取空箱"
        }
        "Truck Gate In to O/B Terminal" | "LADEN GATED IN TERMINAL OR DEPOT" | "OUTBOUND IN CY" => {
            "重柜进港"
        }
        "Vessel Loading" | "LOADED ONTO VESSEL" | "LADEN LOADED ON VESSEL" => "装船",
        "Vessel Discharge" | "IMPORT LADEN DISCHARGED FROM VESSEL" => "卸船",
        "INBOUND IN CY" => "进口进场",
        "TRANSSHIPMENT BETWEEN VESSEL" => "中转换船",
        "INBOUND DELIVERY" | "LADEN RELEASED TO CONSIGNEE" | "Truck Gate Out from I/B Terminal" => {
            "提柜出场"
        }
        "EMPTY CONTAINER RETURN/GATE-IN"
        | "EMPTY GATED IN AT DEPOT"
        | "I/B Empty Container Returned" => "已还空箱",
        "Container Available" => "可提柜",
        "Empty Return" => "已还空箱",
        "Discharged" => "已卸船",
        "On Board" => "已装船",
        "Arrival by Vessel at Port terminal" => "船舶到港",
        "Departure by Vessel at Port terminal" => "船舶离港",
        "Discharge of Laden Equipment from Vessel at Port terminal" => "重柜卸船",
        "Load of Laden Equipment onto Vessel at Port terminal" => "重柜装船",
        "Gate in of Laden Equipment by Truck at Port terminal" => "重柜进港",
        "Gate out of Empty Equipment by Truck at Depot" => "提取空箱",
        "Departure by Truck at Port terminal" => "卡车出场",
        "Arrival by Truck at Port terminal" => "卡车到场",
        _ => s,
    }
}
fn vessel(x: &Value) -> String {
    format!("{} {}", f(x, "vessel"), f(x, "voyage"))
        .trim()
        .to_owned()
}
struct ResultSet {
    row: TrackingRow,
    sea: SeaDetails,
    events: Vec<Event>,
    ships: Vec<String>,
}
impl ResultSet {
    fn accepts(&self, cn: &str) -> bool {
        is_box(cn)
            && (!is_box(&self.row.number) || self.row.number == cn)
            && !self.sea.containers.iter().any(|c| c[0] == cn)
    }
    fn push(&mut self, cn: &str, date: &str, place: String, status: &str, planned: bool) {
        if date.is_empty() || status.is_empty() {
            return;
        }
        let t = time(date);
        let desc = format!("{cn} · {}", label(status));
        if !planned && t >= self.row.latest_event_time {
            self.row.latest_event_time = t.clone();
            self.row.latest_event_description = desc.clone();
            self.row.latest_event_location = place.clone();
        }
        self.events.push(Event {
            time: t,
            place,
            description: desc,
            planned,
        });
    }
    fn leg(&mut self, leg: &Value, from: &str, to: &str, ship: String, eta: String, actual: bool) {
        add(&mut self.ships, ship.clone());
        let mut route = format!("{ship} · {} → {}", f(leg, from), f(leg, to));
        self.row.estimated_delivery.clear();
        if !eta.is_empty() {
            let phase = if actual { "实际" } else { "预计" };
            self.row.estimated_delivery = format!("{phase}到港 {eta}");
            route.push_str(&format!(" · {}", self.row.estimated_delivery));
        }
        add(&mut self.sea.voyages, route);
    }
    fn movements(&mut self, cn: String, size: String, events: &Value, source: Source) {
        if !self.accepts(&cn) {
            return;
        }
        let mut latest = String::new();
        let mut status = String::new();
        for e in list(events) {
            let (raw, place, desc) = match source {
                Source::Pil => (f(e, "event_date"), f(e, "port_name"), f(e, "event_name")),
                Source::Sitc => (
                    f(e, "date"),
                    f(e, "port"),
                    f(e, "description").to_uppercase(),
                ),
                Source::Esl => {
                    let inner = id(&f(e, "containerNo"));
                    if !inner.is_empty() && inner != cn {
                        continue;
                    }
                    (f(e, "activityDate"), f(e, "portName"), f(e, "movementDesc"))
                }
                _ => unreachable!(),
            };
            let planned = raw.starts_with('*');
            let value = raw.trim_start_matches('*').trim();
            let date = if let Ok(day) = chrono::NaiveDate::parse_from_str(value, "%d-%b-%Y") {
                day.to_string()
            } else if value
                .get(..10)
                .is_some_and(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok())
            {
                time(value)
            } else {
                continue;
            };
            if desc.is_empty() {
                continue;
            }
            if !planned && date > latest {
                latest = date.clone();
                status = label(&desc).to_owned();
            }
            if source == Source::Sitc && self.sea.voyages.is_empty() && !f(e, "vessel").is_empty() {
                add(&mut self.ships, vessel(e));
            }
            self.push(&cn, &date, place, &desc, planned);
        }
        if !latest.is_empty() || self.events.iter().any(|ev| ev.description.starts_with(&cn)) {
            self.sea.containers.push([cn, size, status, latest]);
        }
    }
    fn pil(&mut self, x: &Value) {
        let bill = id(&f(x, "ref_number"));
        let cn = id(&f(x, "container_refnum"));
        if is_box(&self.row.number) && !cn.is_empty() && cn != self.row.number {
            return;
        }
        if !is_box(&self.row.number) && bill != self.row.number {
            return;
        }
        self.sea.bill = bill;
        self.sea.loading = f(x, "place_of_receipt");
        self.sea.discharge = f(x, "place_of_delivery");
        let size = f(x, "containers_num");
        if x["type"] == "B/L" && !is_box(&cn) {
            if !self.sea.loading.is_empty() && !self.sea.discharge.is_empty() {
                self.row.status = "仅航线摘要".into();
                self.row.error = None;
                self.row.sub_status = size;
                add(
                    &mut self.sea.notes,
                    "提单未返回分柜轨迹，请使用柜号查询。".into(),
                );
            }
            return;
        }
        for leg in list(&x["transhipments"]) {
            self.leg(
                leg,
                "port_name",
                "next_port_name",
                vessel(leg),
                f(leg, "next_port_arrival"),
                false,
            );
        }
        self.movements(
            if cn.is_empty() {
                self.row.number.clone()
            } else {
                cn
            },
            size,
            &x["events"],
            Source::Pil,
        );
    }
    fn sitc(&mut self, x: &Value) {
        if x["tracking_type"] == "BillOfLading" {
            self.sea.bill = self.row.number.clone()
        }
        self.sea.loading = f(x, "port_of_load");
        self.sea.discharge = f(x, "port_of_discharge");
        for leg in list(&x["vessel_schedule"]) {
            let ata = f(leg, "ata");
            let actual = !ata.is_empty();
            self.leg(
                leg,
                "from",
                "to",
                vessel(leg),
                if actual { ata } else { f(leg, "eta") },
                actual,
            );
        }
        for c in list(&x["containers"]) {
            self.movements(
                id(&f(c, "containerNumber")),
                f(c, "containerType"),
                &c["events"],
                Source::Sitc,
            );
        }
    }
    fn esl(&mut self, x: &Value) {
        let bill = id(&f(x, "blNo"));
        if !is_box(&self.row.number) && bill != self.row.number {
            return;
        }
        self.sea.bill = bill;
        self.sea.loading = f(x, "originPortDesc");
        self.sea.discharge = f(x, "dischargePortDesc");
        for leg in list(&x["transportPlan"]) {
            let ship = format!(
                "{} {}{}",
                f(leg, "vesselName"),
                f(leg, "voyage"),
                f(leg, "bound")
            );
            self.leg(leg, "polName", "podName", ship, f(leg, "podEta"), false);
        }
        for c in list(&x["movementList"]) {
            let events = &c["containerActivity"];
            self.movements(
                id(&f(c, "containerNo")),
                f(&events[0], "eqpTypeId"),
                events,
                Source::Esl,
            );
        }
    }
    fn oocl(&mut self, x: &Value) {
        if x["found"] != true {
            return;
        }
        let ship = format!("{} {}", f(x, "vesselName"), f(x, "voyage"))
            .trim()
            .to_string();
        for c in list(&x["containers"]) {
            let cn = id(&f(c, "containerNumber"));
            if !self.accepts(&cn) {
                continue;
            }
            let status = f(c, "latestEvent");
            let date = f(c, "latestEventTime");
            let mut location = f(c, "latestEventLocation");
            if status.is_empty() && date.is_empty() {
                continue;
            }
            let zone = f(c, "latestEventTimezone");
            if !zone.is_empty() {
                location.push_str(&format!(" ({zone})"));
            }
            self.push(&cn, &date, location, &status, false);
            self.sea
                .containers
                .push([cn, f(c, "sizeType"), label(&status).into(), time(&date)]);
        }
        if self.sea.containers.is_empty() {
            return;
        }
        self.sea.loading = f(x, "portOfLoading");
        self.sea.discharge = f(x, "portOfDischarge");
        self.sea.bill = list(&x["billOfLadingNumbers"])
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" / ");
        add(&mut self.ships, ship.clone());
        for (k, actual, action, port) in [
            (
                "departureTime",
                "departureIsActual",
                "离港",
                &self.sea.loading,
            ),
            (
                "arrivalTime",
                "arrivalIsActual",
                "到港",
                &self.sea.discharge,
            ),
        ] {
            let date = time(&f(x, k));
            if date.is_empty() {
                continue;
            }
            let phase = if x[actual] == true {
                "实际"
            } else {
                "预计"
            };
            let msg = format!("{phase}{action} {date}");
            add(&mut self.sea.voyages, format!("{ship} · {port} · {msg}"));
            if action == "到港" {
                self.row.estimated_delivery = msg
            }
        }
        add(
            &mut self.sea.notes,
            "东方海外显示航程及各柜最新状态，完整历史请到官网核实。".into(),
        );
    }
    fn yml(&mut self, x: &Value) {
        let cn = id(&f(x, "container_number"));
        if !self.accepts(&cn) {
            return;
        }
        let mut moves = list(&x["dcsa_events"]);
        if moves.is_empty() {
            moves = list(&x["Activities_Array"])
        }
        let mut latest = String::new();
        for e in moves.iter().rev() {
            let action = f(e, "status");
            let place = f(e, "location");
            let date = f(e, "date");
            let ship = f(e, "vessel_name");
            let planned = match f(e, "event_type").as_str() {
                "Actual" => false,
                "" => e["is_current"] != true,
                _ => true,
            };
            if !planned && date > latest {
                latest = date.clone()
            }
            if action.contains("Departure by Vessel") || action == "On Board" {
                if self.sea.loading.is_empty() {
                    self.sea.loading = place.clone()
                } else if self.sea.loading != place {
                    add(&mut self.sea.transfers, place.clone())
                }
                add(&mut self.ships, ship.clone());
            }
            if action.contains("Arrival by Vessel") {
                self.sea.discharge = place.clone();
                self.row.estimated_delivery = format!(
                    "{}到港 {}",
                    if planned { "预计" } else { "实际" },
                    time(&date)
                );
            }
            let description = format!("{} {ship}", label(&action)).trim().to_owned();
            if action.contains("by Vessel") {
                add(
                    &mut self.sea.voyages,
                    format!(
                        "{} · {place} · {}{description}",
                        time(&date),
                        if planned { "预计" } else { "" }
                    ),
                );
            }
            self.push(&cn, &date, place, &description, planned);
        }
        let status = f(x, "current_status");
        if status.is_empty() && moves.is_empty() {
            return;
        }
        if moves.is_empty() {
            self.row.latest_event_location = f(x, "current_location")
        }
        self.sea.containers.push([
            cn,
            format!("{}{}", f(x, "container_size"), f(x, "container_type")),
            label(&status).into(),
            time(&latest),
        ]);
    }
    fn whl(&mut self, x: &Value) {
        let bl = &x["bl_detail"];
        let booking = &x["booking_detail"];
        let summary = &booking["summary"];
        let from = f(summary, "Port of Loading & Estimated Departure Date");
        let to = f(summary, "Port of Discharging & Estimated Arrival Date");
        self.sea.loading = from.split(" - ").next().unwrap_or_default().into();
        self.sea.discharge = to.split(" - ").next().unwrap_or_default().into();
        if let Some((_, eta)) = to.split_once(" - ") {
            self.row.estimated_delivery = format!("预计到港 {eta}")
        }
        if x["search_type"] == "bl" {
            self.sea.bill = self.row.number.clone()
        }
        self.sea.weight = f(bl, "bl_weight");
        self.sea.quantity = f(bl, "bl_total_quantity");
        let ship = format!("{} {}", f(summary, "Vessel"), f(summary, "Voyage"))
            .trim()
            .to_string();
        add(&mut self.ships, ship.clone());
        let onboard = f(&x["tracking_info"], "Onboard Date").replace('/', "-");
        if !onboard.is_empty() {
            add(&mut self.sea.voyages, format!("{ship} · 装船 {onboard}"))
        }
        for c in list(&bl["containers"]) {
            let cn = id(&f(c, "ctnr_no"));
            if !self.accepts(&cn) {
                continue;
            }
            if let Some(b) = list(&booking["containers"])
                .iter()
                .find(|b| id(&f(b, "ctnr_no")) == cn)
            {
                for (key, loc, action) in [
                    ("gate_out_time", "out_depot", "出场"),
                    ("gete_in_time", "in_depot", "进场"),
                ] {
                    self.push(&cn, &f(b, key).replace('/', "-"), f(b, loc), action, false);
                }
            }
            let mut status = f(c, "current_status");
            if status == "Full Container(Fcl) Discharged From Vessel Or Gate In To Pier/Terminal" {
                status = "重柜卸船或进场".into()
            }
            let date = f(c, "status_date").replace('/', "-");
            self.push(
                &cn,
                &date,
                f(&x["tracking_info"], "Ctnr Depot Name"),
                &status,
                false,
            );
            self.sea
                .containers
                .push([cn, f(c, "container"), status, date]);
        }
        add(
            &mut self.sea.notes,
            "万海提供进出场与最新状态，预计到港日来自订舱资料。".into(),
        );
    }
    fn hmm(&mut self, x: &Value) {
        let data = &x["data"];
        let info = &data["cntrInfoTitle"][0];
        self.sea.loading = f(info, "polNm");
        self.sea.discharge = f(info, "podNm");
        self.sea.bill = f(info, "blNo");
        let focus = f(&data["thisData"], "thisCntr");
        for c in list(&data["cntrList"]) {
            let cn = id(&f(c, "cntrNo"));
            if !self.accepts(&cn) {
                continue;
            }
            self.sea.containers.push([
                cn.clone(),
                f(c, "cntrTpszCd"),
                label(&f(c, "finishedActNm")).into(),
                f(c, "finishedActDt"),
            ]);
            if cn != focus && list(&data["cntrList"]).len() > 1 {
                self.push(
                    &cn,
                    &f(c, "finishedActDt"),
                    String::new(),
                    &f(c, "finishedActNm"),
                    false,
                );
                add(
                    &mut self.sea.notes,
                    "部分柜仅提供最新状态，可使用柜号查询明细。".into(),
                );
                continue;
            }
            for e in list(&data["shipmentProgressResult"]) {
                let mut date = f(e, "actlDt");
                let planned = date.is_empty();
                if planned {
                    date = f(e, "estmDt")
                }
                let Ok(dt) = chrono::NaiveDateTime::parse_from_str(&date, "%Y%m%d%H%M") else {
                    continue;
                };
                let local = dt.format("%Y-%m-%d %H:%M").to_string();
                let action = f(e, "actNm");
                if action == "Vessel Arrival at POD" {
                    self.row.estimated_delivery =
                        format!("{}到港 {local}", if planned { "预计" } else { "实际" });
                }
                self.push(
                    &cn,
                    &local,
                    f(e, "locNm"),
                    &format!("{} {}", label(&action), f(e, "trsptnMod")),
                    planned,
                );
            }
        }
        for leg in list(&data["vesselMovementResult"]) {
            let ship = f(leg, "vvdNm");
            let from = f(leg, "polNm");
            if from != self.sea.loading {
                add(&mut self.sea.transfers, from.clone())
            }
            add(&mut self.ships, ship.clone());
            add(
                &mut self.sea.voyages,
                format!("{ship} · {from} → {}", f(leg, "podNm")),
            );
        }
    }
    fn zim(&mut self, x: &Value) {
        for unit in list(&x["unitListItem"]) {
            self.zim_box(unit, &unit["vpBrl"]["vpBrl"]);
        }
        for bl in list(&x["consgListItem"]) {
            if id(&f(bl, "referenceNo")) != self.row.number {
                continue;
            }
            if bl["referenceType"] == "BL" {
                self.sea.bill = self.row.number.clone()
            }
            for unit in list(&bl["consDetails"]["consContainers"]["consContainersItem"]) {
                self.zim_box(unit, &bl["blRouteLeg"]["vpBrl"]);
            }
        }
    }
    fn zim_box(&mut self, c: &Value, route: &Value) {
        let cn = id(&format!("{}{}", f(c, "unitPrefix"), f(c, "unitNo")));
        if !self.accepts(&cn) {
            return;
        }
        let mut size = f(c, "cargoType");
        let mut last = String::new();
        let mut status = String::new();
        for e in list(&c["unitActivities"]["unitActivitiesItem"]) {
            let date = f(e, "activityDateTz");
            let desc = match f(e, "activityCode").as_str() {
                "OCLE" => "提取空箱".into(),
                "IEXF" => "重柜进港".into(),
                "LODF" => "装船".into(),
                "CNT_VESSEL_DEPARTURE" => "船舶离港".into(),
                "CNT_VESSEL_ARRIVAL" => "船舶到港".into(),
                "DITF" => "目的港卸船".into(),
                _ => f(e, "activityDesc"),
            };
            if size.is_empty() {
                size = f(e, "cargoType")
            }
            if date >= last {
                last = date.clone();
                status = desc.clone()
            }
            self.push(&cn, &date, f(e, "placeFromDesc"), &desc, false);
        }
        for leg in list(route) {
            if leg["transportType"] != "V" {
                continue;
            }
            let from = f(leg, "portNameFrom");
            let to = f(leg, "portNameTo");
            if self.sea.loading.is_empty() {
                self.sea.loading = from.clone()
            }
            let ship = format!(
                "{} {}{}",
                f(leg, "vesselName"),
                f(leg, "voyage"),
                f(leg, "leg")
            )
            .trim()
            .to_string();
            add(&mut self.ships, ship.clone());
            self.sea.discharge = to.clone();
            let summary = time(&f(leg, "arrivalDateDt"));
            let port = f(leg, "portCodeTo");
            let actual = list(&c["unitActivities"]["unitActivitiesItem"])
                .iter()
                .rev()
                .find(|e| {
                    e["activityCode"] == "CNT_VESSEL_ARRIVAL"
                        && !port.is_empty()
                        && e["placeFrom"] == port
                })
                .map(|e| time(&f(e, "activityDateTz")))
                .filter(|v| !v.is_empty());
            if leg["arrivalInd"] == "ATA"
                && !summary.is_empty()
                && actual.as_ref().is_some_and(|t| t != &summary)
            {
                add(
                    &mut self.sea.notes,
                    format!("{cn} 航程摘要到港时间为 {summary}，与轨迹不同，已采用到港事件时间。"),
                );
            }
            let date = actual.as_ref().unwrap_or(&summary);
            let phase = if actual.is_some() || leg["arrivalInd"] == "ATA" {
                "实际"
            } else {
                "预计"
            };
            if !date.is_empty() {
                self.row.estimated_delivery = format!("{phase}到港 {date}")
            }
            add(
                &mut self.sea.voyages,
                format!("{ship} · {from} → {to} · {phase}到港 {date}"),
            );
        }
        if !status.is_empty() || !list(route).is_empty() {
            self.sea.containers.push([cn, size, status, time(&last)])
        }
    }
}
pub(super) fn korean(
    ns: &[String],
    code: &str,
    name: &str,
    items: &Value,
    details: &Value,
) -> Vec<Shipment> {
    ns.iter()
        .map(|cn| {
            let matches =
                |x: &&Value| x["reference"] == *cn && x["carrier"] == code && x["mode"] == "direct";
            let summary = list(items).iter().find(matches).unwrap_or(&Value::Null);
            let detail = list(details).iter().find(matches).unwrap_or(&Value::Null);
            let mut s = ResultSet {
                row: super::empty_row(cn, format!("{name} 未查到该柜，请核对承运人或使用官网")),
                sea: SeaDetails::default(),
                events: vec![],
                ships: vec![],
            };
            s.row.carrier = name.into();
            let result = if summary.is_null() { detail } else { summary };
            if result["result"] == "HISTORICAL" {
                s.row.error = Some("只查到超过 90 天的历史航次，请到官网核对".into())
            }
            if result["result"] == "TRACKED" {
                s.sea.loading = f(summary, "origin");
                s.sea.discharge = f(summary, "destination");
                let arrival = f(summary, "arrivalTime");
                if !arrival.is_empty() {
                    let phase = match f(summary, "basis").as_str() {
                        "ATA" => "实际到港",
                        "ETA" => "预计到港",
                        _ => "到港时间待确认",
                    };
                    s.row.estimated_delivery = format!("{phase} {arrival}");
                }
                if detail["result"] == "TRACKED" {
                    for e in list(&detail["events"]) {
                        if e["container"] != *cn {
                            continue;
                        }
                        let mut text = movement_label(&f(e, "label").replace("<br>", " "));
                        if text.is_empty() {
                            continue;
                        }
                        let ship = vessel(e);
                        if !ship.is_empty() {
                            add(&mut s.ships, ship.clone());
                            if !text.contains(&ship) {
                                text.push_str(&format!(" · {ship}"))
                            }
                        }
                        if !e["actual"].is_boolean() {
                            text = format!("待确认 · {text}")
                        }
                        s.push(
                            cn,
                            &f(e, "local"),
                            f(e, "location"),
                            &text,
                            e["actual"] != true,
                        );
                    }
                }
                if s.events.is_empty() {
                    s.push(
                        cn,
                        &f(summary, "lastEventAt"),
                        f(summary, "lastPlace"),
                        &f(summary, "latestActual"),
                        false,
                    );
                    s.sea
                        .notes
                        .push("本次只取得最新状态，完整轨迹请到官网核对。".into());
                }
                if !s.events.is_empty() {
                    s.events.sort_by(|a, b| b.time.cmp(&a.time));
                    if s.ships.is_empty() {
                        add(
                            &mut s.ships,
                            format!("{} {}", f(summary, "lastEventVessel"), f(summary, "voyage"))
                                .trim()
                                .to_owned(),
                        )
                    }
                    s.sea.vessel = s.ships.join(" / ");
                    s.row.sub_status = s.sea.vessel.clone();
                    s.row.status = s
                        .row
                        .latest_event_description
                        .split_once(" · ")
                        .map(|(_, v)| v.to_owned())
                        .unwrap_or_else(|| "待确认".into());
                    s.sea.containers.push([
                        cn.clone(),
                        f(summary, "size"),
                        s.row.status.clone(),
                        s.row.latest_event_time.clone(),
                    ]);
                    s.row.sea = Some(s.sea);
                    s.row.error = None;
                }
            }
            Shipment {
                row: s.row,
                events: s.events,
            }
        })
        .collect()
}

pub(super) fn assemble(source: Source, ns: &[String], rows: &[Value]) -> Vec<Shipment> {
    let (name, key) = match source {
        Source::Oocl => ("东方海外 OOCL", "trackingNumber"),
        Source::Yml => ("阳明海运 YML", "queried_number"),
        Source::Pil => ("太平船务 PIL", "tracking_number"),
        Source::Sitc => ("海丰国际 SITC", "tracking_number"),
        Source::Esl => ("阿联酋航运 ESL", "tracking_number"),
        Source::Whl => ("万海 WHL", "tracking_number"),
        Source::Hmm => ("韩新海运 HMM", "tracking_number"),
        Source::Zim => ("以星 ZIM", "tracking_number"),
        _ => unreachable!(),
    };
    ns.iter()
        .map(|n| {
            let mut s = ResultSet {
                row: super::empty_row(n, format!("{name} 未返回匹配记录，请核对单号或到官网补查")),
                sea: SeaDetails::default(),
                events: vec![],
                ships: vec![],
            };
            s.row.carrier = name.into();
            for x in rows.iter().filter(|x| {
                id(&f(x, key)) == *n
                    || (source == Source::Whl
                        && n.strip_prefix("WHLC") == Some(id(&f(x, key)).as_str()))
            }) {
                match source {
                    Source::Oocl => s.oocl(x),
                    Source::Yml => s.yml(x),
                    Source::Pil => s.pil(x),
                    Source::Sitc => s.sitc(x),
                    Source::Esl => s.esl(x),
                    Source::Whl => s.whl(x),
                    Source::Hmm => s.hmm(x),
                    Source::Zim => s.zim(x),
                    _ => unreachable!(),
                }
            }
            if let Some(first) = s.sea.containers.first() {
                s.row.error = None;
                s.row.status =
                    if !first[2].is_empty() && s.sea.containers.iter().all(|c| c[2] == first[2]) {
                        format!("{} 个柜 · {}", s.sea.containers.len(), first[2])
                    } else {
                        format!("{} 个柜 · 查看航程", s.sea.containers.len())
                    };
                s.sea.vessel = s.ships.join(" / ");
                s.row.sub_status = s.sea.vessel.clone();

                s.events.sort_by(|a, b| b.time.cmp(&a.time));
            }
            if s.row.error.is_none() {
                s.row.sea = Some(s.sea);
            }
            Shipment {
                row: s.row,
                events: s.events,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn translate_vessel_movements_without_losing_voyage() {
        assert_eq!(
            movement_label("'SM KWANGYANG 2608E' POD Berthing Destination"),
            "目的港靠泊 · SM KWANGYANG 2608E"
        );
        assert_eq!(movement_label("Return (1/1)"), "还柜 (1/1)");
        assert_eq!(
            movement_label("Empty Container Returned from Customer"),
            "已还空箱"
        );
    }

    #[test]
    fn korean_ignores_foreign_boxes_and_unconfirmed_arrivals() {
        let data = serde_json::json!([{"reference":"SKHU9817567","carrier":"SNKO","mode":"direct","result":"TRACKED","events":[
        {"container":"SKHU9817567","label":"Pickup","local":"2026-11-26 05:31","actual":true},
        {"container":"SKHU9817567","label":"Arrival","local":"2026-12-29 05:00","actual":null},
        {"container":"SKHU9973030","label":"Other","local":"2026-12-31","actual":true}]}]);
        let rows = korean(
            &["SKHU9817567".into(), "SKHU9973030".into()],
            "SNKO",
            "长锦",
            &Value::Null,
            &data,
        );
        assert_eq!(rows[0].events.len(), 2);
        assert_eq!(rows[0].row.status, "Pickup");
        assert!(rows[0].events[0].planned && rows[0].events[0].description.contains("待确认"));
        assert!(rows[1].row.error.is_some());
    }
    #[test]
    fn pil_keeps_plans_out_of_latest_and_handles_summary_only() {
        let data = serde_json::json!([
        {"tracking_number":"PCIU0000001","events":[
            {"event_date":"2026-11-01","event_name":"Vessel Loading"},
            {"event_date":"* 2027-01-01","event_name":"Vessel Discharge"},
            {"event_date":"Information Not Available","event_name":"Empty Return"}]},
        {"tracking_number":"ABC600000001","type":"B/L","ref_number":"ABC600000001",
         "place_of_receipt":"A","place_of_delivery":"B","containers_num":"1X40HC"}]);
        let rows = assemble(
            Source::Pil,
            &["PCIU0000001".into(), "ABC600000001".into()],
            data.as_array().unwrap(),
        );
        assert_eq!(rows[0].events.len(), 2);
        assert!(rows[0].events[0].planned);
        assert_eq!(rows[0].row.latest_event_time, "2026-11-01");
        assert_eq!(rows[1].row.status, "仅航线摘要");
        assert!(rows[1].row.sea.as_ref().unwrap().containers.is_empty());
    }
    #[test]
    fn esl_matches_box_and_orders_month_names() {
        let data = serde_json::json!([{"tracking_number":"DFSU0000001","movementList":[
        {"containerNo":"DFSU0000002","containerActivity":[{"activityDate":"01-Dec-2026","movementDesc":"other"}]},
        {"containerNo":"DFSU0000001","containerActivity":[{"activityDate":"29-Jul-2026","movementDesc":"A"},{"activityDate":"02-Aug-2026","movementDesc":"B"}]}]}]);
        let rows = assemble(
            Source::Esl,
            &["DFSU0000001".into()],
            data.as_array().unwrap(),
        );
        assert_eq!(rows[0].events.len(), 2);
        assert_eq!(rows[0].row.latest_event_time, "2026-08-02");
    }
    #[test]
    fn sitc_keeps_bl_and_box_histories_separate() {
        let data = serde_json::json!([
        {"tracking_number":"SITGTEST12345","tracking_type":"BillOfLading","containers":[{"containerNumber":"SEGU0000001","events":[{"date":"2026-07-01","description":"loaded onto vessel"}]}]},
        {"tracking_number":"SEGU0000001","containers":[{"containerNumber":"SEGU0000001","events":[{"date":"2026-12-01","description":"INBOUND DELIVERY"}]}]}]);
        let rows = assemble(
            Source::Sitc,
            &["SEGU0000001".into(), "SITGTEST12345".into()],
            data.as_array().unwrap(),
        );
        assert_eq!(rows[0].row.latest_event_time, "2026-12-01");
        assert_eq!(rows[1].row.latest_event_time, "2026-07-01");
    }
    #[test]
    fn oocl_normalizes_and_matches() {
        let x = json!({"trackingNumber":"OOLU1234567","found":true,"containers":[{"containerNumber":"OOLU123456-7","latestEvent":"Container Available","latestEventTime":"2026-01-02T11:22"},{"containerNumber":"OOLU7654321","latestEvent":"Empty Return"}]});
        let v = assemble(
            Source::Oocl,
            &["OOLU1234567".into(), "OOLU7654321".into()],
            &[x],
        );
        assert_eq!(v[0].events.len(), 1);
        assert_eq!(
            v[0].row.sea.as_ref().unwrap().containers[0][0],
            "OOLU1234567"
        );
        assert!(v[1].row.error.is_some());
    }
    #[test]
    fn no_false_hits() {
        for src in [
            Source::Hmm,
            Source::Whl,
            Source::Zim,
            Source::Yml,
            Source::Oocl,
        ] {
            assert!(assemble(
                src,
                &["TEST1234567".into()],
                &[json!({"trackingNumber":"TEST1234567","found":false})]
            )[0]
            .row
            .error
            .is_some());
        }
    }
    #[test]
    #[ignore]
    fn replay_carriers() {
        let d = std::env::temp_dir();
        let mut all = vec![];
        for (src, file, ids, ship) in [
            (
                Source::Oocl,
                "oocl",
                vec!["OOLU2344780820", "OOLU6460865"],
                "CMA CGM JEAN GABRIEL",
            ),
            (
                Source::Pil,
                "pilhit",
                vec!["PCIU8901160", "PCIU1180102", "PCIU1811126"],
                "",
            ),
            (Source::Sitc, "sitc", vec!["SITGWUDAG17712"], "YOUCAN"),
            (Source::Sitc, "sitc", vec!["SEGU6624580"], "ZHONG WAI"),
            (Source::Esl, "esl", vec!["DFSU6932654"], "ESL NINGBO"),
            (Source::Esl, "eslbl", vec!["EMIVCHNQIN040160"], "ESL NINGBO"),
            (Source::Yml, "yang-ming", vec!["YMMU1316813"], "YM UPWARD"),
            (
                Source::Zim,
                "zim3",
                vec!["ZIMUSNH22842410", "ZCSU9037280"],
                "SPARROW",
            ),
            (
                Source::Hmm,
                "hmm",
                vec!["HDMUSGZM26933400", "HMMU6124694"],
                "RUBY TOWER",
            ),
            (
                Source::Whl,
                "wanhai",
                vec!["WHLC027G821133", "WHSU6871227"],
                "WAN HAI A10",
            ),
        ] {
            let data: Vec<Value> = serde_json::from_slice(
                &std::fs::read(d.join(format!("lt-tri-{file}.json"))).unwrap(),
            )
            .unwrap();
            let rows = assemble(
                src,
                &ids.iter().map(|n| n.to_string()).collect::<Vec<_>>(),
                &data,
            );
            for s in &rows {
                println!(
                    "{} {} {} {}",
                    s.row.number,
                    s.events.len(),
                    s.row.status,
                    s.row.sub_status
                );
                assert!(
                    s.row.error.is_none()
                        && s.row.sub_status.contains(ship)
                        && !s.events.is_empty()
                );
            }
            if src == Source::Zim {
                for x in &rows {
                    assert!(x.row.estimated_delivery.starts_with("实际到港 2026-12-24"));
                }
            }
            all.extend(rows);
        }
        std::fs::write(
            d.join("lt-tri-render.json"),
            serde_json::to_vec(&all).unwrap(),
        )
        .unwrap();
        super::super::excel::export_results(
            &all.into_iter().map(|s| s.row).collect::<Vec<_>>(),
            d.join("lt-tri-check.xlsx").to_str().unwrap(),
        )
        .unwrap();
    }
}

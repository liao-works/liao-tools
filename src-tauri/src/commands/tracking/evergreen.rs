use crate::models::tracking::{SeaDetails, TrackingRow};
use scraper::{Html, Selector};
use std::time::Duration;

const URL: &str = "https://ct.shipmentlink.com/servlet/TDB1_CargoTracking.do";

fn bill(input: &str) -> Result<&str, String> {
    let id = input.strip_prefix("EGLV").unwrap_or(input);
    if id.len() == 12 && id.bytes().all(|b| b.is_ascii_digit()) {
        Ok(id)
    } else {
        Err("请填写 12 位长荣提单号，可带 EGLV 前缀".into())
    }
}

fn date(s: &str) -> String {
    chrono::NaiveDate::parse_from_str(s, "%b-%d-%Y")
        .map(|d| d.to_string())
        .unwrap_or_default()
}

fn parse(input: &str, html: &str) -> Result<TrackingRow, String> {
    let id = bill(input)?;
    let doc = Html::parse_document(html);
    let tr = Selector::parse("tr").unwrap();
    let mut data = SeaDetails::default();
    let mut matched = false;
    let mut containers = false;
    let mut eta = String::new();
    for row in doc.select(&tr) {
        let cells: Vec<String> = row
            .child_elements()
            .filter(|e| matches!(e.value().name(), "td" | "th"))
            .map(|e| {
                e.text()
                    .flat_map(str::split_whitespace)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        if cells.iter().any(|s| s.len() > 512) {
            continue;
        }
        for pair in cells.windows(2) {
            let v = &pair[1];
            match pair[0].as_str() {
                "B/L No." => matched = v.replace(' ', "") == format!("EGLV{id}"),
                "Vessel Voyage on B/L" => data.vessel = v.clone(),
                "Port of Loading" => data.loading = v.clone(),
                "Port of Discharge" => data.discharge = v.clone(),
                "Gross Weight" => data.weight = v.clone(),
                "Measurement" => data.volume = v.clone(),
                "Manifest Quantity" => data.quantity = v.clone(),
                _ => {}
            }
        }
        if cells.len() == 9 && cells[0] == "Container No." && cells[7] == "Current Status" {
            containers = true;
        } else if containers
            && cells.len() == 9
            && cells[0].len() == 11
            && cells[0].bytes().all(|c| c.is_ascii_alphanumeric())
        {
            data.containers.push([
                cells[0].clone(),
                cells[1].clone(),
                cells[7].clone(),
                date(&cells[8]),
            ]);
        }
    }
    if !matched {
        return Err("长荣未返回匹配的提单，请核对号码或到官网查询".into());
    }
    for node in doc.root_element().text() {
        if let Some((_, tail)) = node.split_once("Estimated Date of Arrival at Destination") {
            eta = date(
                tail.trim_start_matches(|c: char| c.is_whitespace() || c == ':')
                    .split_whitespace()
                    .next()
                    .unwrap_or_default(),
            );
            break;
        }
    }
    if eta.is_empty() {
        let text = doc
            .root_element()
            .text()
            .flat_map(str::split_whitespace)
            .collect::<Vec<_>>()
            .join(" ");
        if let Some((_, tail)) = text.split_once("Estimated Date of Arrival at Destination") {
            eta = date(
                tail.trim_start_matches([' ', ':'])
                    .split_whitespace()
                    .next()
                    .unwrap_or_default(),
            );
        }
    }
    if data.containers.is_empty() && eta.is_empty() && data.vessel.is_empty() {
        return Err("长荣页面缺少货物信息，请到官网核实".into());
    }
    let mut result = super::empty_row(input, String::new());
    result.error = None;
    result.carrier = "长荣海运 Evergreen".into();
    result.sub_status = data.vessel.clone();
    result.status = "已查到提单".into();
    if !eta.is_empty() {
        result.estimated_delivery = format!("预计到达 {eta}");
    }
    if data.containers.len() == 1 {
        let c = &data.containers[0];
        result.latest_event_time = c[3].clone();
        result.latest_event_description = c[2].clone();
        if c[2].starts_with("Loaded (FCL) on ") {
            result.status = "已装船".into();
        } else if !c[2].is_empty() {
            result.status = c[2].clone();
        }
    } else if !data.containers.is_empty() {
        result.status = format!("共 {} 个柜，详见各柜状态", data.containers.len());
    }
    result.sea = Some(data);
    Ok(result)
}

#[tauri::command]
pub async fn tracking_evergreen_query(number: String) -> Result<TrackingRow, String> {
    let id = bill(&number)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "无法初始化长荣查询")?;
    let fields = [
        ("BL", id),
        ("CNTR", ""),
        ("bkno", ""),
        ("TYPE", "BL"),
        ("SEL", "s_bl"),
        ("NO", ""),
        ("NO", ""),
        ("NO", ""),
        ("NO", ""),
        ("NO", ""),
        ("NO", id),
    ];
    let resp = client
        .post(URL)
        .header("Referer", URL)
        .form(&fields)
        .send()
        .await
        .map_err(|_| "长荣连接失败或超时，请稍后再试")?;
    if !resp.status().is_success() {
        return Err(format!(
            "长荣官网暂不可用（{}），请到官网核实",
            resp.status()
        ));
    }
    let html = resp.text().await.map_err(|_| "长荣响应读取失败")?;
    parse(&number, &html)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn match_only_requested_bill() {
        let html="<table><tr><td>B/L No.</td><td>EGLV 001234567890</td><td>Gross Weight</td><td>15 KGS</td></tr></table><p>Estimated Date of Arrival at Destination : <b>JAN-26-2027</b></p>";
        assert!(parse("001234567891", html).is_err());
        assert!(parse("001234567890", "Login").is_err());
        let r = parse("EGLV001234567890", html).unwrap();
        assert_eq!(r.estimated_delivery, "预计到达 2027-01-26");
        assert_eq!(r.sea.unwrap().weight, "15 KGS");
        assert!(bill("EGSU1234567").is_err());
    }
    #[tokio::test]
    #[ignore]
    async fn live_bill() {
        let n = std::env::var("EVERGREEN_TEST_BILL").unwrap();
        let row = tracking_evergreen_query(n).await.unwrap();
        println!("{row:?}");
        let path = std::env::temp_dir().join("lt-evergreen-check.xlsx");
        super::super::excel::export_results(&[row], path.to_str().unwrap()).unwrap();
    }
}

//! 中联官网货物跟踪，按官网返回的 booking + COP 逐柜关联。
use super::apify::field as f;
use crate::models::tracking::{Event, SeaDetails, Shipment};
use futures_util::{stream, StreamExt};
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;

fn is_box(n: &str) -> bool {
    n.len() == 11
        && n.bytes().take(4).all(|v| v.is_ascii_uppercase())
        && n.bytes().skip(4).all(|v| v.is_ascii_digit())
}
async fn request(client: &Client, cmd: &str, args: &[(&str, &str)]) -> Result<Vec<Value>, String> {
    let req = if cmd == "121" {
        client
            .get("https://www.culines.com/search/getInfo")
            .query(&[("type", "2"), ("f_cmd", cmd), ("search_type", "B")])
    } else {
        client
            .get("https://www.culines.com/search/getCommon")
            .query(&[
                (
                    "address_url",
                    "https://eservice.culines.com/gnoss/CUP_HOM_3301GS.do",
                ),
                ("curl_type", "post"),
                ("f_cmd", cmd),
            ])
    };
    let data: Value = req
        .query(args)
        .header("Referer", "https://www.culines.com/site/bill")
        .header("X-Requested-With", "XMLHttpRequest")
        .send()
        .await
        .and_then(|x| x.error_for_status())
        .map_err(|_| "中联官网暂时无法连接，请稍后重试")?
        .json()
        .await
        .map_err(|_| "中联官网返回异常，请在官网补查")?;
    if data["TRANS_RESULT_KEY"] == "F" {
        return Err("中联官网查询失败".into());
    }
    if data["count"] == "0" || data["count"] == 0 {
        return Ok(vec![]);
    }
    data.get("list")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| "中联官网返回格式异常".into())
}

use super::carriers::movement_label as status;

async fn lookup(client: &Client, n: &str) -> Result<Shipment, String> {
    let by_box = is_box(n);
    let mut boxes = if by_box {
        request(client, "122", &[("cntr_no", n)]).await?
    } else {
        request(client, "121", &[("search_name", n)]).await?
    };
    if by_box {
        boxes.truncate(1);
    }
    let mut seen = std::collections::HashSet::new();
    boxes.retain(|b| {
        let cn = if by_box { n.to_owned() } else { f(b, "cntrNo") };
        let matched = if by_box {
            f(b, "cntrNo").is_empty() || f(b, "cntrNo") == n
        } else {
            ["bkgNo", "dspBkgNo", "blNo"].iter().any(|k| f(b, k) == n)
        };
        matched && is_box(&cn) && !f(b, "bkgNo").is_empty() && seen.insert(cn)
    });
    let first = boxes
        .first()
        .ok_or("中联未查到匹配记录，请核对船司或主提单号")?;
    let bill = f(first, "bkgNo");
    let mut sea = SeaDetails {
        bill: bill.clone(),
        ..Default::default()
    };
    let mut row = super::empty_row(n, String::new());
    row.carrier = "中联航运 CUL".into();
    let mut events = vec![];
    let route = request(client, "124", &[("bkg_no", &bill)])
        .await
        .unwrap_or_default();
    let mut ships = vec![];
    for leg in route {
        let ship = format!(
            "{} {}{}",
            f(&leg, "vslEngNm"),
            f(&leg, "skdVoyNo"),
            f(&leg, "skdDirCd")
        );
        let from = f(&leg, "polNm");
        let to = f(&leg, "podNm");
        if sea.loading.is_empty() {
            sea.loading = from.clone()
        } else if !from.is_empty() {
            sea.transfers.push(from.clone())
        }
        sea.discharge = to.clone();
        sea.voyages.push(format!(
            "{ship} · {from} → {to} · ETD {} · ETA {}",
            f(&leg, "etd"),
            f(&leg, "eta")
        ));
        ships.push(ship);
    }
    sea.vessel = ships.join(" / ");
    row.sub_status = sea.vessel.clone();
    // 并发限制为三柜；详情不可用时仍保留提单上的各柜摘要。
    let mut details = stream::iter(boxes)
        .map(|b| async move {
            let cn = if by_box {
                n.to_owned()
            } else {
                f(&b, "cntrNo")
            };
            let cop = f(&b, "copNo");
            let booking = f(&b, "bkgNo");
            let list = if cop.is_empty() {
                vec![]
            } else {
                request(
                    client,
                    "125",
                    &[("cntr_no", &cn), ("bkg_no", &booking), ("cop_no", &cop)],
                )
                .await
                .unwrap_or_default()
            };
            (cn, cop, b, list)
        })
        .buffered(3);
    while let Some((cn, cop, b, list)) = details.next().await {
        let mut last = f(&b, "eventDt");
        let mut desc = status(&f(&b, "statusNm"));
        let mut location = f(&b, "placeNm");
        let before = events.len();
        for e in list {
            if f(&e, "copNo") != cop {
                continue;
            }
            let date = f(&e, "eventDt");
            let text = status(&f(&e, "statusNm"));
            if date.is_empty() || text.is_empty() {
                continue;
            }
            let place = [f(&e, "placeNm"), f(&e, "yardNm")]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let planned = e["actTpCd"] != "A";
            if !planned && date >= last {
                last = date.clone();
                desc = text.clone();
                location = place.clone();
            }
            events.push(Event {
                time: date,
                description: format!("{cn} · {text}"),
                place,
                planned,
            });
        }
        if events.len() == before {
            sea.notes.push(format!("{cn} 暂无轨迹明细，请在官网补查。"))
        }
        if !last.is_empty() && last >= row.latest_event_time {
            row.latest_event_time = last.clone();
            row.latest_event_description = format!("{cn} · {desc}");
            row.latest_event_location = location;
        }
        sea.containers.push([cn, f(&b, "cntrTpszNm"), desc, last]);
    }
    if events.is_empty() && row.latest_event_time.is_empty() {
        return Err("中联暂未返回轨迹，请到官网补查".into());
    }
    events.sort_by(|a, b| b.time.cmp(&a.time));
    row.error = None;
    let label = &sea.containers[0][2];
    row.status = if !label.is_empty() && sea.containers.iter().all(|v| v[2] == *label) {
        format!("{} 个柜 · {label}", sea.containers.len())
    } else {
        format!("{} 个柜 · 查看轨迹", sea.containers.len())
    };
    row.sea = Some(sea);
    Ok(Shipment { row, events })
}

#[tauri::command]
pub async fn tracking_cul_query(number: String) -> Result<Shipment, String> {
    if !is_box(&number)
        && !(number.starts_with("CUL")
            && (10..=20).contains(&number.len())
            && number.bytes().all(|c| c.is_ascii_alphanumeric()))
    {
        return Err("请输入中联提单号或柜号".into());
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(18))
        .build()
        .map_err(|_| "无法初始化中联查询")?;
    tokio::time::timeout(Duration::from_secs(90), lookup(&client, &number))
        .await
        .map_err(|_| "中联查询超时，请稍后重试")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "访问中联官网"]
    async fn live_cul() {
        let mut rows = vec![];
        for (n, count) in [("CULU5902410", 1), ("CULVSHA2625465", 6)] {
            let s = tracking_cul_query(n.into()).await.unwrap();
            let sea = s.row.sea.as_ref().unwrap();
            println!("{} {} {} {:?}", n, s.events.len(), sea.vessel, sea.notes);
            assert_eq!(sea.containers.len(), count);
            assert!(s
                .events
                .iter()
                .any(|e| e.description.starts_with("CULU5902410")));
            rows.push(s);
        }
        std::fs::write(
            std::env::temp_dir().join("cul31-render.json"),
            serde_json::to_vec(&rows).unwrap(),
        )
        .unwrap();
    }
}

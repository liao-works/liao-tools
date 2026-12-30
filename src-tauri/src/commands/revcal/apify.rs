use crate::core::apify::{acquire_account, check_free_balance, load_accounts, send_json, CheckOutcome};
use crate::models::revcal::{
    format_dimensions_official, RevCalBatchResult, RevCalProduct, RevCalQueryResult,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

fn domain(cc: &str) -> Result<String, String> {
    match cc {
        "GB" => Ok(".co.uk".into()),
        "TR" => Ok(".com.tr".into()),
        "BE" => Ok(".com.be".into()),
        "DE" | "FR" | "IT" | "ES" | "IN" | "AE" | "SA" | "NL" | "SE" | "PL" | "EG" | "IE" => {
            Ok(format!(".{}", cc.to_ascii_lowercase()))
        }
        _ => Err("Apify 暂不支持此站点".into()),
    }
}

fn product(row: &Value) -> Result<RevCalProduct, String> {
    let dim = match row["package_dimension_unit"].as_str() {
        Some("inches") => 2.54,
        Some("centimeters") => 1.,
        Some("millimeters") => 0.1,
        _ => return Err("缺少包装尺寸单位或单位不支持".into()),
    };
    let mass = match row["package_weight_unit"].as_str() {
        Some("pounds") => 453.59237,
        Some("kilograms") => 1000.,
        Some("grams") => 1.,
        _ => return Err("缺少包装重量单位或单位不支持".into()),
    };
    let measure = |key: &str, scale: f64| {
        row[key]
            .as_f64()
            .filter(|n| *n > 0.)
            .map(|n| (n * scale * 10000.).round() / 10000.)
    };
    let mut p = RevCalProduct {
        asin: row["asin"].as_str().unwrap_or_default().into(),
        title: row["title"].as_str().unwrap_or_default().into(),
        brand: row["brand"].as_str().map(String::from),
        product_link: row["link"]
            .as_str()
            .filter(|u| u.starts_with("https://www.amazon.") && u.contains("/dp/"))
            .map(String::from),
        image_url: row["image"]
            .as_str()
            .filter(|x| x.starts_with("https://"))
            .map(String::from),
        length: measure("package_length", dim),
        width: measure("package_width", dim),
        height: measure("package_height", dim),
        weight: measure("package_weight", mass),
        dimension_unit: Some("centimeters".into()),
        weight_unit: Some("grams".into()),
        ..Default::default()
    };
    if [p.length, p.width, p.height, p.weight].contains(&None) {
        return Err("包装尺寸或重量不完整，请核实".into());
    }
    p.dimensions_official = format_dimensions_official(&p);
    Ok(p)
}

fn assemble(codes: Vec<String>, rows: &[Value], cc: &str) -> RevCalBatchResult {
    let mut index = HashMap::new();
    for row in rows {
        let country = row["country_code"].as_str().unwrap_or_default();
        if country != cc && !(cc == "GB" && country == "UK") {
            continue;
        }
        if let Some(id) = row["asin"].as_str() {
            index.insert(id, row);
        }
    }
    let results: Vec<_> = codes
        .into_iter()
        .map(|code| {
            let result = index
                .get(code.to_ascii_uppercase().as_str())
                .ok_or_else(|| "未返回对应站点的精确 ASIN，请核实".to_string())
                .and_then(|row| product(row));
            let (products, error) = match result {
                Ok(p) => (vec![p], None),
                Err(e) => (vec![], Some(e)),
            };
            RevCalQueryResult {
                code,
                products,
                error,
            }
        })
        .collect();
    let total = results.len();
    let success = results.iter().filter(|r| r.found()).count();
    RevCalBatchResult {
        total,
        success,
        failed: total - success,
        cancelled: false,
        results,
    }
}

pub async fn search(codes: Vec<String>, cc: &str, slot: Option<u8>) -> Result<RevCalBatchResult, String> {
    let domain = domain(cc)?;
    let ids: HashSet<_> = codes.iter().map(|s| s.to_ascii_uppercase()).collect();
    if ids.is_empty()
        || ids.len() > 100
        || ids
            .iter()
            .any(|s| s.len() != 10 || !s.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err("Apify 每批支持 1 至 100 个不同的 10 位 ASIN".into());
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(210))
        .build()
        .map_err(|_| "无法创建 Apify 客户端")?;
    // 包含 512 MB 启动费。向上取整到美分，并在 Apify 端限制本次总费用。
    let cents = (2 * ids.len() + 1).div_ceil(10);
    let token = if let Some(id) = slot {
        if !(1..=4).contains(&id) {
            return Err("请选择 Apify 账号 1 至 4".into());
        }
        let key = id.to_string();
        let account = load_accounts()
            .into_iter()
            .find(|account| account.id == key)
            .ok_or_else(|| format!("未配置 Apify 账号 {id}"))?;
        match check_free_balance(&client, &account.token, cents).await {
            CheckOutcome::Ready => account.token,
            CheckOutcome::Skip(reason) => return Err(format!("Apify 账号 {id}：{reason}")),
            CheckOutcome::Cooldown(_) => return Err(format!("Apify 账号 {id} 暂不可用")),
        }
    } else {
        acquire_account(&client, cents, |_| async { CheckOutcome::Ready })
            .await?
            .token
    };
    let url = format!("https://api.apify.com/v2/acts/easyparser~amazon-package-dimensions/run-sync-get-dataset-items?memory=512&timeout=180&maxTotalChargeUsd=0.{cents:02}");
    let rows = send_json(
        client
            .post(url)
            .bearer_auth(token)
            .json(&json!({"domain":domain,"asins":ids})),
    )
    .await?;
    Ok(assemble(
        codes,
        rows.as_array().ok_or("Apify 数据集无效")?,
        cc,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn match_by_asin_and_country_with_package_only() {
        let row = json!({"asin":"B0DP4C1HBL","country_code":"UK","package_length":6.692913379,"package_width":3.5826771617,"package_height":1.4566929119,"package_dimension_unit":"inches","package_weight":0.4188782978,"package_weight_unit":"pounds","product_weight":1});
        let r = assemble(
            vec!["B0BSFLXQR4".into(), "b0dp4c1hbl".into()],
            &[row.clone()],
            "GB",
        );
        assert_eq!(r.success, 1);
        assert!(r.results[0].error.is_some());
        let p = &r.results[1].products[0];
        assert_eq!(
            (p.length, p.width, p.height, p.weight),
            (Some(17.), Some(9.1), Some(3.7), Some(190.))
        );
        assert_eq!(assemble(vec!["B0DP4C1HBL".into()], &[row], "DE").success, 0);
        assert!(product(&json!({"product_weight":1})).is_err());
    }
}

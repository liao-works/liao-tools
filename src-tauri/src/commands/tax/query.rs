use crate::commands::tax::database::TaxDatabase;
use crate::models::tax::{TaxBatchCodeItem, TaxTariff};
use anyhow::Result;
use std::collections::HashMap;

/// 查询处理器
pub struct TaxQuery;

impl TaxQuery {
    /// 精确查询
    pub fn exact_search(db: &TaxDatabase, code: &str) -> Result<Option<TaxTariff>> {
        let normalized_code = Self::normalize_code(code);
        if normalized_code.len() != 10 {
            return Ok(None);
        }
        let mut result = db.get_tariff(&normalized_code)?;
        
        if let Some(ref mut tariff) = result {
            tariff.similarity = Some(1.0); // 精确匹配相似度为1
        }
        
        Ok(result)
    }

    /// 批量精确查询（严格按输入顺序返回，保留重复与空行；重复编码走缓存避免重复查库）
    pub fn batch_exact_search(db: &TaxDatabase, inputs: &[String]) -> Result<Vec<TaxBatchCodeItem>> {
        Self::batch_exact_search_with_lookup(inputs, |code| db.get_tariff(code))
    }

    pub fn batch_exact_search_with_lookup<F>(
        inputs: &[String],
        mut lookup: F,
    ) -> Result<Vec<TaxBatchCodeItem>>
    where
        F: FnMut(&str) -> Result<Option<TaxTariff>>,
    {
        let mut cache: HashMap<String, Option<TaxTariff>> = HashMap::new();
        let mut items = Vec::with_capacity(inputs.len());

        for (i, raw) in inputs.iter().enumerate() {
            let trimmed = raw.trim();
            let index = i + 1;

            if trimmed.is_empty() {
                items.push(TaxBatchCodeItem {
                    index,
                    input: String::new(),
                    normalized_code: None,
                    status: "blank".to_string(),
                    message: None,
                    tariff: None,
                });
                continue;
            }

            if trimmed
                .chars()
                .any(|c| !c.is_ascii_digit() && c != '-' && !c.is_ascii_whitespace())
            {
                items.push(TaxBatchCodeItem {
                    index,
                    input: trimmed.to_string(),
                    normalized_code: None,
                    status: "invalid".to_string(),
                    message: Some("编码只能包含数字、空格和连字符".to_string()),
                    tariff: None,
                });
                continue;
            }

            let digits: String = trimmed.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.len() != 10 {
                items.push(TaxBatchCodeItem {
                    index,
                    input: trimmed.to_string(),
                    normalized_code: None,
                    status: "invalid".to_string(),
                    message: Some(format!("需 10 位数字编码（当前 {} 位）", digits.len())),
                    tariff: None,
                });
                continue;
            }

            let cached = if let Some(entry) = cache.get(&digits) {
                entry.clone()
            } else {
                let mut found = lookup(&digits)?;
                if let Some(ref mut tariff) = found {
                    tariff.similarity = Some(1.0);
                }
                cache.insert(digits.clone(), found.clone());
                found
            };

            match cached {
                Some(tariff) => items.push(TaxBatchCodeItem {
                    index,
                    input: trimmed.to_string(),
                    normalized_code: Some(digits),
                    status: "found".to_string(),
                    message: None,
                    tariff: Some(tariff),
                }),
                None => items.push(TaxBatchCodeItem {
                    index,
                    input: trimmed.to_string(),
                    normalized_code: Some(digits),
                    status: "not_found".to_string(),
                    message: Some("本地税率库未找到该编码".to_string()),
                    tariff: None,
                }),
            }
        }

        Ok(items)
    }
    
    /// 模糊查询
    pub fn fuzzy_search(db: &TaxDatabase, query: &str, limit: usize) -> Result<Vec<TaxTariff>> {
        let normalized_query = Self::normalize_code(query);
        
        if normalized_query.len() < 4 || normalized_query.len() > 10 {
            return Ok(Vec::new());
        }
        
        // 先尝试精确匹配
        if let Some(exact_result) = Self::exact_search(db, &normalized_query)? {
            return Ok(vec![exact_result]);
        }
        
        // 获取所有记录并计算相似度
        let all_tariffs = db.get_all_tariffs()?;
        let mut scored_results: Vec<(f64, TaxTariff)> = all_tariffs
            .into_iter()
            .filter_map(|mut tariff| {
                let similarity = Self::calculate_similarity(&normalized_query, &tariff.code);
                if similarity > 0.2 {
                    // 相似度阈值
                    tariff.similarity = Some(similarity);
                    Some((similarity, tariff))
                } else {
                    None
                }
            })
            .collect();
        
        // 按相似度降序排序
        scored_results.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        
        // 取前limit个结果
        Ok(scored_results.into_iter().take(limit).map(|(_, t)| t).collect())
    }
    
    /// 计算相似度（前缀匹配权重0.7 + 编辑距离权重0.3）
    fn calculate_similarity(code1: &str, code2: &str) -> f64 {
        if code1.is_empty() || code2.is_empty() {
            return 0.0;
        }
        
        // 计算最长公共前缀
        let prefix_len = code1
            .chars()
            .zip(code2.chars())
            .take_while(|(c1, c2)| c1 == c2)
            .count();
        
        let max_len = code1.len().max(code2.len());
        let prefix_score = if max_len > 0 {
            prefix_len as f64 / max_len as f64
        } else {
            0.0
        };
        
        // 计算编辑距离相似度
        let edit_score = strsim::normalized_levenshtein(code1, code2);
        
        // 综合得分：前缀匹配权重0.7，编辑距离权重0.3
        prefix_score * 0.7 + edit_score * 0.3
    }
    
    /// 标准化编码（只保留数字）
    fn normalize_code(code: &str) -> String {
        // Never silently erase letters/symbols and match a different HS code.
        if code.chars().any(|c| !c.is_ascii_digit() && c != '-' && !c.is_ascii_whitespace()) {
            return String::new();
        }
        code.chars().filter(|c| c.is_ascii_digit()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_normalize_code() {
        assert_eq!(TaxQuery::normalize_code("0101-210-000"), "0101210000");
        assert_eq!(TaxQuery::normalize_code("0101 210 000"), "0101210000");
        assert_eq!(TaxQuery::normalize_code("abc0101210000xyz"), "");
    }
    
    #[test]
    fn test_calculate_similarity() {
        // 完全相同
        assert!((TaxQuery::calculate_similarity("0101210000", "0101210000") - 1.0).abs() < 0.01);
        
        // 相同前缀：5 位公共前缀 + 1 处编辑距离，理论值 0.5×0.7 + 0.9×0.3 = 0.62
        let sim = TaxQuery::calculate_similarity("0101210000", "0101220000");
        assert!((sim - 0.62).abs() < 0.01);
        
        // 完全不同
        let sim = TaxQuery::calculate_similarity("0000000000", "9999999999");
        assert!(sim < 0.3);
    }

    fn dummy_tariff(code: &str, rate: &str) -> TaxTariff {
        TaxTariff {
            code: code.to_string(),
            description: Some(format!("desc {}", code)),
            rate: rate.to_string(),
            url: format!("https://example.com/{}", code),
            north_ireland_rate: Some("2%".to_string()),
            north_ireland_url: None,
            other_rate: None,
            anti_dumping_rate: None,
            countervailing_rate: None,
            ni_anti_dumping_rate: None,
            ni_countervailing_rate: None,
            trade_remedy_details: None,
            rate_options: None,
            last_updated: None,
            uk_source_version: None,
            ni_source_version: None,
            uk_verified_at: None,
            ni_verified_at: None,
            uk_rate_status: None,
            ni_rate_status: None,
            similarity: None,
        }
    }

    #[test]
    fn batch_exact_search_preserves_order_duplicates_and_blanks() {
        let inputs = vec![
            "0201100000".to_string(),
            "".to_string(),
            "0101210000".to_string(),
            "0201100000".to_string(),
            "9999999999".to_string(),
            "   ".to_string(),
        ];
        let mut calls = 0usize;
        let result = TaxQuery::batch_exact_search_with_lookup(&inputs, |code| {
            calls += 1;
            Ok(match code {
                "0101210000" => Some(dummy_tariff(code, "0%")),
                "0201100000" => Some(dummy_tariff(code, "12%")),
                _ => None,
            })
        })
        .unwrap();

        assert_eq!(calls, 3, "duplicate code should hit cache");
        assert_eq!(result.len(), 6);
        assert_eq!(
            result.iter().map(|r| (r.index, r.status.as_str())).collect::<Vec<_>>(),
            vec![
                (1, "found"),
                (2, "blank"),
                (3, "found"),
                (4, "found"),
                (5, "not_found"),
                (6, "blank"),
            ]
        );
        assert_eq!(result[0].tariff.as_ref().unwrap().rate, "12%");
        assert_eq!(result[2].tariff.as_ref().unwrap().rate, "0%");
        assert_eq!(result[3].tariff.as_ref().unwrap().rate, "12%");
        assert_eq!(result[4].normalized_code.as_deref(), Some("9999999999"));
    }

    #[test]
    fn batch_exact_search_normalizes_spaces_and_hyphens() {
        let inputs = vec!["0101 210 000".to_string(), "0101-210-000".to_string()];
        let mut calls = 0usize;
        let result = TaxQuery::batch_exact_search_with_lookup(&inputs, |code| {
            calls += 1;
            assert_eq!(code, "0101210000");
            Ok(Some(dummy_tariff(code, "4%")))
        })
        .unwrap();

        assert_eq!(calls, 1);
        assert_eq!(result[0].status, "found");
        assert_eq!(result[0].input, "0101 210 000");
        assert_eq!(result[0].normalized_code.as_deref(), Some("0101210000"));
        assert_eq!(result[1].status, "found");
    }

    #[test]
    fn batch_exact_search_marks_invalid_chars_and_length() {
        let inputs = vec!["850760".to_string(), "85076000A0".to_string(), "12345678901".to_string()];
        let mut calls = 0usize;
        let result = TaxQuery::batch_exact_search_with_lookup(&inputs, |_| {
            calls += 1;
            Ok(None)
        })
        .unwrap();

        assert_eq!(calls, 0);
        assert!(result.iter().all(|r| r.status == "invalid"));
        assert_eq!(result[0].message.as_deref(), Some("需 10 位数字编码（当前 6 位）"));
        assert_eq!(result[1].message.as_deref(), Some("编码只能包含数字、空格和连字符"));
        assert_eq!(result[2].message.as_deref(), Some("需 10 位数字编码（当前 11 位）"));
    }
}

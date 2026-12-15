//! Fan-out có giới hạn cho daemon chỉ nhận một client_id.
use super::{ApiClient, LogQuery};
use crate::models::{LogListResponse, LogPage, LogTurnListResponse};
use std::collections::BTreeMap;

impl ApiClient {
    pub fn requests_for(&self, q: &LogQuery, ids: &[String]) -> Result<LogListResponse, String> {
        fetch(
            q,
            ids,
            |q| self.log_requests(q),
            |r| r.timestamp,
            "cache_hit_pct",
        )
    }

    pub fn turns_for(&self, q: &LogQuery, ids: &[String]) -> Result<LogTurnListResponse, String> {
        fetch(
            q,
            ids,
            |q| self.log_turns(q),
            |t| t.started_at,
            "avg_cache_pct",
        )
    }
}

fn fetch<T: Send>(
    q: &LogQuery,
    ids: &[String],
    load: impl Fn(&LogQuery) -> Result<LogPage<T>, String> + Sync,
    time: fn(&T) -> f64,
    cache_key: &str,
) -> Result<LogPage<T>, String> {
    if ids.len() <= 1 {
        return load(&LogQuery {
            client_id: ids.first().cloned().unwrap_or_default(),
            ..q.clone()
        });
    }
    let limit = q.page_size.max(1);
    let end = q.page.max(1).saturating_mul(limit);
    let prefix = |id: &String| -> Result<_, String> {
        let mut sub = LogQuery {
            client_id: id.clone(),
            page: 1,
            page_size: end.min(100),
            ..q.clone()
        };
        let mut part = load(&sub)?;
        // Giữ page_size cố định; total và summary chỉ lấy ở trang đầu.
        let need = end.min(part.total);
        while (part.items.len() as i64) < need {
            sub.page += 1;
            let next = load(&sub)?;
            if next.items.is_empty() {
                return Err("Dữ liệu thay đổi khi gộp trang, hãy tải lại".into());
            }
            part.items.extend(next.items);
        }
        part.items.truncate(end as usize);
        Ok(part)
    };
    let mut parts = Vec::new();
    for batch in ids.chunks(6) {
        std::thread::scope(|scope| -> Result<(), String> {
            let jobs: Vec<_> = batch.iter().map(|id| scope.spawn(|| prefix(id))).collect();
            for job in jobs {
                parts.push(job.join().map_err(|_| "Lỗi luồng tải log")??);
            }
            Ok(())
        })?;
    }
    Ok(merge(
        parts,
        (end - limit) as usize,
        limit as usize,
        time,
        cache_key,
    ))
}

fn merge<T>(
    parts: Vec<LogPage<T>>,
    offset: usize,
    limit: usize,
    time: fn(&T) -> f64,
    cache_key: &str,
) -> LogPage<T> {
    let total: i64 = parts.iter().map(|p| p.total).sum();
    let mut summary = BTreeMap::new();
    // Không cộng % hoặc trung bình trên trang. Thiếu số thô ở một
    // client có dữ liệu => bỏ chỉ số, UI hiện — thay vì ước lượng.
    let sum = |key: &str, alternate: &str| -> Option<f64> {
        parts
            .iter()
            .filter(|p| p.total > 0)
            .map(|p| {
                p.summary
                    .get(key)
                    .or_else(|| p.summary.get(alternate))
                    .copied()
            })
            .sum()
    };
    if let (Some(input), Some(cached)) = (
        sum("input_tokens", "total_input_tokens"),
        sum("cached_tokens", "total_cached_tokens"),
    ) {
        summary.insert("input_tokens".into(), input);
        summary.insert("cached_tokens".into(), cached);
        if input > 0.0 {
            summary.insert(cache_key.into(), 100.0 * cached / input);
        }
    }
    let cost: Option<f64> = parts
        .iter()
        .filter(|p| p.total > 0)
        .map(|p| {
            p.summary.get("total_cost_vnd").copied().or_else(|| {
                p.summary
                    .get("avg_cost_per_turn_vnd")
                    .map(|avg| avg * p.total as f64)
            })
        })
        .sum();
    if let Some(cost) = cost {
        summary.insert("total_cost_vnd".into(), cost);
        if total > 0 {
            summary.insert("avg_cost_per_turn_vnd".into(), cost / total as f64);
        }
    }
    let seconds = |t: f64| if t > 1e12 { t / 1000.0 } else { t };
    let mut items: Vec<_> = parts.into_iter().flat_map(|p| p.items).collect();
    items.sort_by(|a, b| seconds(time(b)).total_cmp(&seconds(time(a))));
    LogPage {
        total,
        summary,
        items: items.into_iter().skip(offset).take(limit).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{LogRequestItem, LogTurnItem};

    #[test]
    fn requests_global_page_and_cache_from_totals() {
        let page = |times: &[f64], input, cached, cost| LogPage {
            total: times.len() as i64,
            items: times
                .iter()
                .map(|&timestamp| LogRequestItem {
                    timestamp,
                    ..Default::default()
                })
                .collect(),
            summary: [
                ("input_tokens".into(), input),
                ("cached_tokens".into(), cached),
                ("total_cost_vnd".into(), cost),
            ]
            .into(),
        };
        let result = merge(
            vec![
                page(&[9., 4., 1.], 100., 40., 32.),
                page(&[7., 6., 2.], 300., 0., 8.),
            ],
            2,
            3,
            |i| i.timestamp,
            "cache_hit_pct",
        );
        assert_eq!(result.total, 6);
        assert_eq!(
            result.items.iter().map(|r| r.timestamp).collect::<Vec<_>>(),
            [6., 4., 2.]
        );
        assert_eq!(result.summary["cache_hit_pct"], 10.);
        assert_eq!(result.summary["total_cost_vnd"], 40.);
    }

    #[test]
    fn turns_weight_cost_and_omit_cache_without_tokens() {
        let page = |started_at, total, price| LogPage {
            total,
            items: vec![LogTurnItem {
                started_at,
                ..Default::default()
            }],
            summary: [
                ("avg_cost_per_turn_vnd".into(), price),
                ("avg_cache_pct".into(), 45.),
            ]
            .into(),
        };
        let result = merge(
            vec![
                page(1_700_000_000_000., 3, 4.),
                page(1_700_000_001., 1, 12.),
            ],
            0,
            1,
            |t| t.started_at,
            "avg_cache_pct",
        );
        assert_eq!(result.items[0].started_at, 1_700_000_001.);
        assert_eq!(result.total, 4);
        assert_eq!(result.summary["avg_cost_per_turn_vnd"], 6.);
        assert!(!result.summary.contains_key("avg_cache_pct"));
    }

    #[test]
    fn deep_page_reads_more_than_one_chunk_without_double_count() {
        let q = LogQuery {
            page: 3,
            page_size: 50,
            q: "ok".into(),
            client_id: "a".into(),
            ..Default::default()
        };
        assert!(q.facets_variant().client_id.is_empty());
        let rows = fetch(
            &q,
            &["a".into(), "b".into()],
            |sub| {
                assert_eq!(sub.q, "ok");
                let start = (sub.page - 1) * sub.page_size;
                let base = if sub.client_id == "a" { 500 } else { 250 };
                Ok(LogPage {
                    total: 200,
                    items: (start..start + sub.page_size).map(|i| base - i).collect(),
                    summary: Default::default(),
                })
            },
            |n| *n as f64,
            "cache_hit_pct",
        )
        .unwrap();
        assert_eq!(rows.total, 400);
        assert_eq!(rows.items, (351..=400).rev().collect::<Vec<_>>());
    }
}

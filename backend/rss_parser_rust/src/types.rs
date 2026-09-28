use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use thesis_ingest::feed::types::ParseResult;

/// Serializes an entire [`ParseResult`] into a nested Python dictionary
/// suitable for returning to Python callers.
///
/// The returned dict contains `articles`, `source_stats`, and `metrics`
/// keys.
pub fn parse_result_to_pydict<'py>(
    py: Python<'py>,
    result: &ParseResult,
) -> PyResult<Bound<'py, PyDict>> {
    let dict = PyDict::new_bound(py);

    let article_dicts = PyList::empty_bound(py);
    for article in &result.articles {
        let item = PyDict::new_bound(py);
        item.set_item("title", &article.title)?;
        item.set_item("link", &article.link)?;
        item.set_item("description", &article.description)?;
        item.set_item("published", &article.published)?;
        item.set_item("source", &article.source)?;
        item.set_item("authors", &article.authors)?;
        item.set_item("author_urls", &article.author_urls)?;
        item.set_item("image", &article.image)?;
        item.set_item("category", &article.category)?;
        article_dicts.append(item)?;
    }
    dict.set_item("articles", article_dicts)?;

    let stats_dict = PyDict::new_bound(py);
    for (name, stat) in &result.source_stats {
        let stat_dict = PyDict::new_bound(py);
        stat_dict.set_item("name", &stat.name)?;
        stat_dict.set_item("status", &stat.status)?;
        stat_dict.set_item("article_count", stat.article_count)?;
        stat_dict.set_item("error_message", &stat.error_message)?;

        if let Some(subs) = &stat.sub_feeds {
            let sub_list = PyList::empty_bound(py);
            for sub in subs {
                let sub_dict = PyDict::new_bound(py);
                sub_dict.set_item("url", &sub.url)?;
                sub_dict.set_item("status", &sub.status)?;
                sub_dict.set_item("article_count", sub.article_count)?;
                sub_dict.set_item("error_message", &sub.error_message)?;
                sub_dict.set_item("fetch_duration_ms", sub.fetch_duration_ms)?;
                sub_dict.set_item("timed_out", sub.timed_out)?;
                sub_list.append(sub_dict)?;
            }
            stat_dict.set_item("sub_feeds", sub_list)?;
        }

        stats_dict.set_item(name, stat_dict)?;
    }
    dict.set_item("source_stats", stats_dict)?;

    let metrics_dict = PyDict::new_bound(py);
    metrics_dict.set_item("total_duration_ms", result.metrics.total_duration_ms)?;
    metrics_dict.set_item("fetch_duration_ms", result.metrics.fetch_duration_ms)?;
    metrics_dict.set_item("parse_duration_ms", result.metrics.parse_duration_ms)?;
    metrics_dict.set_item("articles_parsed", result.metrics.articles_parsed)?;
    metrics_dict.set_item("fetch_attempts", result.metrics.fetch_attempts)?;
    metrics_dict.set_item(
        "fetch_completed_within_2s",
        result.metrics.fetch_completed_within_2s,
    )?;
    metrics_dict.set_item(
        "fetch_completed_within_5s",
        result.metrics.fetch_completed_within_5s,
    )?;
    metrics_dict.set_item("fetch_timed_out", result.metrics.fetch_timed_out)?;
    metrics_dict.set_item("fetch_max_request_ms", result.metrics.fetch_max_request_ms)?;
    dict.set_item("metrics", metrics_dict)?;

    Ok(dict)
}

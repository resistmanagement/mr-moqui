//! Streaming/idempotent maintenance acceptance against the actual search stores.
#![cfg(all(unix, feature = "embedded-postgres", feature = "axum", feature = "telemetry"))]
use crate::common;
use moqui_core::{entity::document::Document, search, telemetry::maintenance};
use moqui_lib::object::Value;

#[test]
fn postgres_rollups_stream_over_a_page_and_retry_without_doubling() {
    if !crate::common::own_process() {
        return;
    }
    verify(None);
}

#[test]
#[ignore = "requires MONITOR_READER_OPENSEARCH_URL"]
fn opensearch_rollups_stream_over_a_page_and_retry_without_doubling() {
    if !crate::common::own_process() {
        return;
    }
    let url = std::env::var("MONITOR_READER_OPENSEARCH_URL").expect("set MONITOR_READER_OPENSEARCH_URL");
    verify(Some(&url));
}

fn verify(url: Option<&str>) {
    const HOUR: i64 = 3_600_000;
    const DAY: i64 = 24 * HOUR;
    let prefix = format!("monitor_rollup_{}_", std::process::id());
    let gate = if let Some(url) = url {
        common::start_with_conf_properties(
            "telemetry-rollup-os",
            None,
            "<search-facade backend=\"opensearch\"/>",
            &[
                ("moqui_conf__search_facade__backend", "opensearch"),
                ("moqui_conf__search_facade__cluster__url", url),
                ("moqui_conf__search_facade__cluster__index_prefix", &prefix),
                ("moqui_conf__search_facade__cluster__run", "false"),
            ],
        )
    } else {
        common::start_with_data("telemetry-rollup-pg", "<entity-facade-xml type=\"seed\"/>")
    };
    let factory = gate.server.factory();
    let facade = search::installed(factory).unwrap();
    let day = jiff::Timestamp::now().as_millisecond().div_euclid(DAY) * DAY - DAY;
    let hour = day + HOUR;
    let documents = (0..1005)
        .map(|at| {
            Document::from_iter([
                ("_id".into(), Value::String(format!("rollup-{at:05}"))),
                ("name".into(), Value::string("rollup-page-fixture")),
                ("series_fingerprint".into(), Value::string("rollup-page-series")),
                ("bucket_start".into(), Value::I64(hour)),
                ("bucket_end".into(), Value::I64(hour + 60_000)),
                ("granularity".into(), Value::string("minute")),
                ("aggregation".into(), Value::string("histogram")),
                ("count".into(), Value::I64(1)),
                ("sum".into(), Value::F64(2.0)),
                ("min".into(), Value::F64(2.0)),
                ("max".into(), Value::F64(2.0)),
                ("bounds".into(), Value::List(vec![Value::F64(1.0), Value::F64(3.0)])),
                (
                    "buckets".into(),
                    Value::List(vec![Value::I64(0), Value::I64(1), Value::I64(0)]),
                ),
            ])
        })
        .collect();
    assert_eq!(facade.index_entries("otel_metrics", documents).unwrap(), 1005);
    // Real normalized OTLP populations exercise the same exponential hour/day
    // persistence path on PostgreSQL and OpenSearch, across differing scales.
    let decoder = moqui_core::telemetry::ingest::Decoder::default();
    for (at, scale, count, zero, buckets, sum) in [(1, 1, 4, 1, vec![1, 2], 3.0), (2, 0, 8, 2, vec![6], 8.0)] {
        let body = serde_json::json!({"resourceMetrics":[{"scopeMetrics":[{"metrics":[{"name":"rollup.exponential",
        "exponentialHistogram":{"aggregationTemporality":1,"dataPoints":[{
            "startTimeUnixNano":(hour+(at-1)*60_000)*1_000_000,"timeUnixNano":(hour+at*60_000)*1_000_000,
            "scale":scale,"count":count,"zeroCount":zero,"sum":sum,"positive":{"offset":0,"bucketCounts":buckets}
        }]}}]}]}]});
        let decoded = decoder
            .decode(
                moqui_core::telemetry::ingest::Signal::Metrics,
                "application/json",
                body.to_string().as_bytes(),
                "rollup-fixture",
            )
            .unwrap();
        assert_eq!(decoded.rejected, 0);
        assert_eq!(facade.index_entries("otel_metrics", decoded.documents).unwrap(), 1);
    }
    for _ in 0..2 {
        let status = maintenance::rollup_metrics(factory).unwrap();
        assert_eq!(status["failed"], Value::I64(0), "{status:?}");
        for (granularity, bucket) in [("hour", hour), ("day", day)] {
            let id = format!("rollup-page-series:{granularity}:{bucket}");
            let stored = facade
                .get_document("otel_metrics", &id)
                .unwrap()
                .unwrap_or_else(|| panic!("missing {id}"));
            assert_eq!(stored["count"], Value::I64(1005));
            assert_eq!(
                moqui_lib::object::to_plain_string(&stored["sum"])
                    .parse::<f64>()
                    .unwrap(),
                2010.0
            );
            assert_eq!(
                stored["buckets"],
                Value::List(vec![Value::I64(0), Value::I64(1005), Value::I64(0)])
            );
            let mut request = search::SearchRequest::new(search::Query::all(vec![
                search::Query::eq("name", Value::string("rollup.exponential")),
                search::Query::eq("granularity", Value::string(granularity)),
            ]));
            request.limit = 2;
            let page = facade
                .search(&search::Target::Index("otel_metrics".into()), &request)
                .unwrap();
            assert_eq!(page.total, 1, "one deterministic exponential rollup per period");
            let raw = moqui_lib::json::to_json(&page.hits[0].body["exponential_histogram"]);
            assert_eq!(raw["scale"], 0);
            assert_eq!(raw["count"], 12);
            assert_eq!(raw["zeroCount"], 3);
            assert_eq!(raw["positive"]["bucketCounts"], serde_json::json!([9]));
            assert_eq!(page.hits[0].body["count"], Value::I64(12));
        }
    }
    let now = jiff::Timestamp::now().as_millisecond();
    let cases = [
        ("otel_spans", "start", None, 7),
        ("otel_logs", "timestamp", None, 7),
        ("otel_errors", "last_seen", None, 90),
        ("monitor_annotations", "time", None, 730),
        ("otel_metrics", "bucket_start", Some("minute"), 7),
        ("otel_metrics", "bucket_start", Some("hour"), 90),
        ("otel_metrics", "bucket_start", Some("day"), 730),
    ];
    for (index, field, granularity, days) in cases {
        let tag = granularity.unwrap_or("signal");
        let documents = [("old", now - (days + 1) * DAY), ("fresh", now - 1000)]
            .into_iter()
            .map(|(age, stamp)| {
                let mut document = Document::from_iter([
                    ("_id".into(), Value::String(format!("retention-{tag}-{age}"))),
                    (field.into(), Value::I64(stamp)),
                ]);
                if let Some(granularity) = granularity {
                    document.insert("granularity".into(), Value::string(granularity));
                }
                document
            })
            .collect();
        assert_eq!(facade.index_entries(index, documents).unwrap(), 2, "{index}/{tag}");
    }
    let status = maintenance::retain(factory).unwrap();
    assert_eq!(status["failed"], Value::I64(0), "{status:?}");
    for (index, _, granularity, _) in cases {
        let tag = granularity.unwrap_or("signal");
        assert!(
            facade
                .get_document(index, &format!("retention-{tag}-old"))
                .unwrap()
                .is_none(),
            "old {index}/{tag} survived retention"
        );
        assert!(
            facade
                .get_document(index, &format!("retention-{tag}-fresh"))
                .unwrap()
                .is_some(),
            "fresh {index}/{tag} was deleted"
        );
    }
}

const HOUR: i64 = 3_600_000;

fn minute(series: &str, at: i64) -> Document {
    Document::from_iter([
        ("_id".into(), Value::String(format!("{series}:minute:{at}"))),
        ("name".into(), Value::string("rollup.gap")),
        ("series_fingerprint".into(), Value::string(series)),
        ("bucket_start".into(), Value::I64(at)),
        ("bucket_end".into(), Value::I64(at + 60_000)),
        ("granularity".into(), Value::string("minute")),
        ("aggregation".into(), Value::string("sum")),
        ("count".into(), Value::I64(1)),
        ("sum".into(), Value::F64(1.0)),
    ])
}

/// The hours that have a summary, and the sum of their counts.
fn hours(facade: &search::SearchFacade) -> (usize, i64) {
    let mut request = search::SearchRequest::new(search::Query::all(vec![
        search::Query::eq("granularity", Value::string("hour")),
        search::Query::eq("name", Value::string("rollup.gap")),
    ]));
    request.limit = 1000;
    let page = facade
        .search(&search::Target::Index("otel_metrics".into()), &request)
        .unwrap();
    let count = |hit: &search::SearchHit| {
        moqui_lib::object::to_plain_string(&hit.body["count"])
            .parse::<i64>()
            .unwrap()
    };
    (page.hits.len(), page.hits.iter().map(count).sum())
}

/// Summaries that stopped for days are caught up a day of hours a run, each hour once, and nothing fails on an empty
/// table.
#[test]
fn a_gap_of_days_is_caught_up_and_an_empty_table_is_no_failure() {
    if !crate::common::own_process() {
        return;
    }
    // without the scheduler, whose own hourly rollup could run in between
    let gate = common::start_with_conf_properties(
        "telemetry-rollup-gap",
        None,
        "",
        &[("moqui_conf__service_facade__scheduled_job_check_time", "0")],
    );
    let factory = gate.server.factory();
    let facade = search::installed(factory).unwrap();
    let status = maintenance::rollup_metrics(factory).unwrap();
    assert_eq!(status["failed"], Value::I64(0), "an empty table: {status:?}");

    // three minutes of each of the last 84 whole hours
    let end = jiff::Timestamp::now().as_millisecond().div_euclid(HOUR) * HOUR;
    let mut documents = (1..=84)
        .flat_map(|back| (0..3).map(move |at| minute("gap", end - back * HOUR + at * 60_000)))
        .collect::<Vec<_>>();
    // one from long before the retention: neither the search for the newest summary nor the work goes back to it
    documents.push(minute("gap", end - 30 * 24 * HOUR));
    assert_eq!(facade.index_entries("otel_metrics", documents).unwrap(), 84 * 3 + 1);
    // 24 hours the first run; then each run does the newest two again, so 22 more
    for expected in [24, 46, 68, 84, 84] {
        let status = maintenance::rollup_metrics(factory).unwrap();
        assert_eq!(status["failed"], Value::I64(0), "{status:?}");
        assert_eq!(hours(&facade), (expected, expected as i64 * 3));
    }

    // a page without the count says so, and has the same hits
    let mut request = search::SearchRequest::new(search::Query::all(vec![
        search::Query::eq("granularity", Value::string("minute")),
        search::Query::eq("name", Value::string("rollup.gap")),
    ]));
    request.limit = 2;
    request.count_total = false;
    let target = search::Target::Index("otel_metrics".into());
    let page = facade.search(&target, &request).unwrap();
    assert_eq!(
        (page.hits.len(), page.total, page.total_relation),
        (2, 2, search::TotalRelation::Page)
    );
    request.count_total = true;
    let page = facade.search(&target, &request).unwrap();
    assert_eq!((page.total, page.total_relation), (253, search::TotalRelation::Eq));
}

/// A server that was off for longer than one run looks ahead goes on after the gap.
#[test]
fn hours_without_any_measure_do_not_stop_the_summaries() {
    if !crate::common::own_process() {
        return;
    }
    let gate = common::start_with_conf_properties(
        "telemetry-rollup-off",
        None,
        "",
        &[("moqui_conf__service_facade__scheduled_job_check_time", "0")],
    );
    let factory = gate.server.factory();
    let facade = search::installed(factory).unwrap();
    let end = jiff::Timestamp::now().as_millisecond().div_euclid(HOUR) * HOUR;
    let documents = [100, 99, 98, 3, 2, 1].map(|back| minute("gap", end - back * HOUR));
    facade.index_entries("otel_metrics", documents[..3].to_vec()).unwrap();
    maintenance::rollup_metrics(factory).unwrap();
    assert_eq!(hours(&facade), (3, 3));
    facade.index_entries("otel_metrics", documents[3..].to_vec()).unwrap();
    let status = maintenance::rollup_metrics(factory).unwrap();
    assert_eq!(status["failed"], Value::I64(0), "{status:?}");
    assert_eq!(hours(&facade), (6, 6));
}

/// By hand: `ROLLUP_ROWS=1650000 cargo test ... a_table_of_a_servers_size -- --ignored --nocapture`. The rows and the
/// gap are a busy server's: seven days of minutes, and summaries that stopped three and a half days ago.
#[test]
#[ignore = "fills a table with ROLLUP_ROWS rows"]
fn a_table_of_a_servers_size_is_caught_up_within_the_time_limit() {
    if !crate::common::own_process() {
        return;
    }
    let rows: i64 = std::env::var("ROLLUP_ROWS").map_or(1_650_000, |rows| rows.parse().unwrap());
    let gate = common::start_with_data("telemetry-rollup-size", "<entity-facade-xml type=\"seed\"/>");
    let factory = gate.server.factory();
    let facade = search::installed(factory).unwrap();
    let end = jiff::Timestamp::now().as_millisecond().div_euclid(HOUR) * HOUR;
    let start = end - 7 * 24 * HOUR;
    facade.index_entries("otel_metrics", vec![minute("s0", start)]).unwrap();
    let tx = factory
        .entity()
        .unwrap()
        .transactions_for("moqui.entity.document.DataDocument")
        .unwrap();
    // `granularity` g of `series` rows a bucket, each bucket `width` long, from `start` until `until`
    let fill = |granularity: &str, series: i64, width: i64, until: i64| {
        let sql = format!(
            "INSERT INTO search.otel_metrics (doc_id, indexed_at, body, f_name, f_series_fingerprint, f_granularity, \
             f_bucket_start, f_aggregation) SELECT 's' || s || ':{granularity}:' || b, now(), jsonb_build_object('_id', \
             's' || s || ':{granularity}:' || b, 'name', 'rollup.gap', 'series_fingerprint', 's' || s, 'granularity', \
             '{granularity}', 'aggregation', 'sum', 'bucket_start', b, 'bucket_end', b + {width}, 'count', 1, 'sum', 1.0, \
             'pad', repeat(md5(s::text), 45)), 'rollup.gap', 's' || s, '{granularity}', to_timestamp(b / 1000.0), 'sum' \
             FROM generate_series({start}::bigint, {until}::bigint - 1, {width}::bigint) b, generate_series(1, {series}) s \
             ON CONFLICT DO NOTHING"
        );
        tx.with_reserve(|conn| conn.execute(&sql, &[])).unwrap()
    };
    let minutes = fill("minute", rows / (7 * 24 * 60), 60_000, end);
    let gap = end - 84 * HOUR;
    let done = fill("hour", 520, HOUR, gap);
    let days = fill("day", 1700, 24 * HOUR, gap);
    tx.with_reserve(|conn| conn.execute("ANALYZE search.otel_metrics", &[]))
        .unwrap();
    println!("minutes {minutes}, hours {done}, days {days}");
    for run in 1..=5 {
        let began = std::time::Instant::now();
        let status = maintenance::rollup_metrics(factory).unwrap();
        println!("run {run}: {:.1} s, {status:?}", began.elapsed().as_secs_f64());
        assert_eq!(status["failed"], Value::I64(0), "{status:?}");
    }
    let mut request = search::SearchRequest::new(search::Query::all(vec![
        search::Query::eq("granularity", Value::string("hour")),
        search::Query::eq("series_fingerprint", Value::string("s1")),
    ]));
    request.limit = 200;
    let page = facade
        .search(&search::Target::Index("otel_metrics".into()), &request)
        .unwrap();
    assert_eq!(page.total, 7 * 24, "each hour has one summary of a series");
}

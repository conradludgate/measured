#![cfg(feature = "thread-local")]

use std::sync::Barrier;
use std::thread;

use measured::label::StaticLabelSet;
use measured::metric::histogram::Thresholds;
use measured::{
    Counter, FixedCardinalityLabel, Histogram, MetricGroup, ThreadLocalCounter, ThreadLocalCounterVec,
    ThreadLocalHistogram,
};
use measured_prometheus_text::BufferedTextEncoder;

fn scrape(group: &impl MetricGroup<BufferedTextEncoder>) -> Vec<u8> {
    let mut enc = BufferedTextEncoder::new();
    group.collect_group_into(&mut enc).unwrap();
    enc.finish().to_vec()
}

#[test]
fn scrapes_sum_active_and_exited_threads() {
    #[derive(MetricGroup)]
    struct Local {
        requests: ThreadLocalCounter,
        latency: ThreadLocalHistogram<2>,
    }
    #[derive(MetricGroup)]
    struct Shared {
        requests: Counter,
        latency: Histogram<2>,
    }
    let limits = Thresholds::with_buckets([1.0, 2.0]);
    let local = Local {
        requests: ThreadLocalCounter::new(),
        latency: ThreadLocalHistogram::with_metadata(limits.clone()),
    };
    let shared = Shared {
        requests: Counter::new(),
        latency: Histogram::with_metadata(limits),
    };
    assert_eq!(scrape(&local), scrape(&shared));

    let written = Barrier::new(4);
    let scraped = Barrier::new(4);
    let active = thread::scope(|scope| {
        for x in [1.0, 2.0, 3.0] {
            scope.spawn({
                let (local, written, scraped) = (&local, &written, &scraped);
                move || {
                    local.requests.local().inc_by(2);
                    local.latency.local().observe(x);
                    written.wait();
                    scraped.wait();
                }
            });
            shared.requests.inc_by(2);
            shared.latency.observe(x);
        }
        written.wait();
        let text = scrape(&local);
        scraped.wait();
        text
    });
    assert_eq!(active, scrape(&shared));
    assert_eq!(scrape(&local), active);
    thread::scope(|scope| {
        scope.spawn(|| local.requests.local().inc());
    });
    assert_eq!(local.requests.get_metric().get(), 7);
}

#[test]
fn wrapping_and_labels() {
    #[derive(Clone, Copy, FixedCardinalityLabel)]
    #[label(singleton = "route")]
    enum Route {
        A,
        B,
    }

    type Counters = ThreadLocalCounterVec<StaticLabelSet<Route>>;
    for counters in [Counters::dense(), Counters::sparse()] {
        let a = counters.with_labels(Route::A);
        let b = counters.with_labels(Route::B);
        counters.get_metric(a).local().inc_by(u64::MAX);
        thread::scope(|scope| {
            scope.spawn(|| {
                counters.get_metric(a).local().inc();
                counters.get_metric(b).local().inc_by(42);
            });
        });
        assert_eq!(counters.get_metric(a).get(), 0);
        assert_eq!(counters.get_metric(b).get(), 42);
    }
}

#[test]
fn counts_and_sum_agree_during_observation() {
    let histogram = ThreadLocalHistogram::with_metadata(Thresholds::with_buckets([1.0]));
    let start = Barrier::new(5);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                start.wait();
                for _ in 0..1000 {
                    histogram.local().observe(1.0);
                }
            });
        }
        start.wait();
        for _ in 0..1000 {
            let sample = histogram.get_metric().sample();
            assert_eq!(sample.sum, sample.count() as f64);
        }
    });
    assert_eq!(histogram.get_metric().sample().count(), 4000);
}

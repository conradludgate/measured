//! Thread-local counters and histograms for series updated by many threads.
//!
//! Each writing thread updates a cache-padded shard. Collection sums those shards into
//! one series with the usual labels. A shard survives thread exit and can be reused by
//! another thread. Each series stores a shard directory inline, including each slot
//! reserved by a dense vector. Shards allocate on first use. Collection visits every
//! initialized shard, and concurrent writes can be seen by the current scrape or the next one.
//!
//! ```
//! use measured::ThreadLocalCounter;
//!
//! let requests = ThreadLocalCounter::new();
//! requests.inc();
//! assert_eq!(requests.get(), 1);
//! ```

use ::thread_local::ThreadLocal;
use crossbeam_utils::CachePadded;

use super::counter::CounterState;
use super::group::{Encoding, HistogramExtras, MetricKind, SampleExtras};
use super::histogram::{HistogramSample, HistogramState, Thresholds};
use super::name::MetricNameEncoder;
use super::{Metric, MetricEncoding, MetricLockGuard, MetricLockGuardRepr, MetricType, MetricVec};
use crate::label::{LabelGroup, LabelGroupSet};

/// A counter with a separate shard per writing thread.
pub type ThreadLocalCounter = Metric<ThreadLocalState<CounterState>>;
/// A labeled family of thread-local counters.
pub type ThreadLocalCounterVec<L> = MetricVec<ThreadLocalState<CounterState>, L>;
/// A histogram with a separate shard per writing thread.
pub type ThreadLocalHistogram<const N: usize> = Metric<ThreadLocalState<HistogramState<N>>>;
/// A labeled family of thread-local histograms.
pub type ThreadLocalHistogramVec<L, const N: usize> = MetricVec<ThreadLocalState<HistogramState<N>>, L>;

/// Per-thread state for a single metric series. All shards share the series metadata.
#[derive(Default)]
pub struct ThreadLocalState<M: Send> {
    shards: ThreadLocal<CachePadded<M>>,
}

impl<M: MetricType + Send> MetricType for ThreadLocalState<M> {
    type Metadata = M::Metadata;
}

impl<M: MetricType + Send> Metric<ThreadLocalState<M>> {
    /// Get this thread's shard, initializing it on first use.
    pub fn local(&self) -> MetricLockGuard<'_, M> {
        MetricLockGuard(
            MetricLockGuardRepr::Dense(self.metric.shards.get_or_default()),
            &self.metadata,
        )
    }
}

impl<M: MetricType + Send> MetricLockGuard<'_, ThreadLocalState<M>> {
    /// Get this thread's shard of the selected series, initializing it on first use.
    pub fn local(&self) -> MetricLockGuard<'_, M> {
        MetricLockGuard(
            MetricLockGuardRepr::Dense(self.shards.get_or_default()),
            self.metadata(),
        )
    }
}

impl ThreadLocalCounter {
    /// Increment this thread's shard by one.
    pub fn inc(&self) {
        self.local().inc();
    }

    /// Increment this thread's shard by `x`.
    pub fn inc_by(&self, x: u64) {
        self.local().inc_by(x);
    }

    /// Sum the counter across all threads.
    pub fn get(&self) -> u64 {
        self.get_metric().get()
    }
}

impl<L: LabelGroupSet> ThreadLocalCounterVec<L> {
    /// Increment the counter for this label group by one.
    pub fn inc(&self, label: L::Group<'_>) {
        self.get_metric(self.with_labels(label)).inc();
    }

    /// Increment the counter for this label group by `x`.
    pub fn inc_by(&self, label: L::Group<'_>, x: u64) {
        self.get_metric(self.with_labels(label)).inc_by(x);
    }

    /// Sum all shards for this label group. A missing series returns zero without creating it.
    pub fn get(&self, label: L::Group<'_>) -> u64 {
        self.find_labels(label)
            .and_then(|id| self.find_metric(id))
            .map_or(0, |metric| metric.get())
    }
}

impl ThreadLocalState<CounterState> {
    /// Increment this thread's shard by one.
    pub fn inc(&self) {
        self.inc_by(1);
    }

    /// Increment this thread's shard by `x`.
    pub fn inc_by(&self, x: u64) {
        self.shards.get_or_default().inc_by(x);
    }

    /// Sum the shards, wrapping on overflow like an ordinary counter.
    pub fn get(&self) -> u64 {
        self.shards
            .iter()
            .fold(0u64, |total, shard| total.wrapping_add(shard.get()))
    }
}

impl MetricEncoding for ThreadLocalState<CounterState> {
    const KIND: MetricKind = MetricKind::Counter;

    fn collect_into<E: Encoding>(
        &self,
        _: &(),
        labels: impl LabelGroup,
        name: impl MetricNameEncoder,
        enc: &mut E,
    ) -> Result<(), E::Err> {
        enc.write_counter(name, labels, self.get(), SampleExtras::NONE)
    }
}

impl<const N: usize> ThreadLocalHistogram<N> {
    /// Record an observation on this thread's shard.
    pub fn observe(&self, x: f64) {
        self.local().observe(x);
    }

    /// Combine the snapshots of all shards, sampling one shard at a time.
    pub fn sample(&self) -> HistogramSample<N> {
        self.get_metric().sample()
    }
}

impl<L: LabelGroupSet, const N: usize> ThreadLocalHistogramVec<L, N> {
    /// Record an observation for this label group on this thread's shard.
    pub fn observe(&self, label: L::Group<'_>, x: f64) {
        self.get_metric(self.with_labels(label)).observe(x);
    }

    /// Combine all shards for this label group. A missing series returns an empty sample
    /// without creating it.
    pub fn sample(&self, label: L::Group<'_>) -> HistogramSample<N> {
        self.find_labels(label)
            .and_then(|id| self.find_metric(id))
            .map_or_else(HistogramSample::default, |metric| metric.sample())
    }
}

impl<const N: usize> MetricLockGuard<'_, ThreadLocalState<HistogramState<N>>> {
    /// Record an observation on this thread's shard.
    pub fn observe(self, x: f64) {
        self.local().observe(x);
    }
}

impl<const N: usize> ThreadLocalState<HistogramState<N>> {
    /// Sum one consistent snapshot per shard. Writers on other shards can continue observing.
    pub fn sample(&self) -> HistogramSample<N> {
        let mut total = HistogramSample::default();
        for shard in self.shards.iter() {
            let sample = shard.sample();
            for (bucket, count) in total.buckets.iter_mut().zip(sample.buckets) {
                *bucket = bucket.wrapping_add(count);
            }
            total.inf = total.inf.wrapping_add(sample.inf);
            total.sum += sample.sum;
        }
        total
    }
}

impl<const N: usize> MetricEncoding for ThreadLocalState<HistogramState<N>> {
    const KIND: MetricKind = MetricKind::Histogram;

    fn collect_into<E: Encoding>(
        &self,
        thresholds: &Thresholds<N>,
        labels: impl LabelGroup,
        name: impl MetricNameEncoder,
        enc: &mut E,
    ) -> Result<(), E::Err> {
        let sample = self.sample();
        enc.write_histogram(
            name,
            labels,
            thresholds.get(),
            &sample.buckets,
            sample.inf,
            sample.sum,
            HistogramExtras::NONE,
        )
    }
}

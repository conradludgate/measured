//! All about metrics

use core::hash::Hash;
use std::hash::BuildHasher;
use std::ops::{Deref, DerefMut};
use std::sync::OnceLock;

use crossbeam_utils::CachePadded;

use self::group::{Encoding, FamilyMeta, MetricKind};
use self::name::MetricNameEncoder;
use crate::label::{LabelGroup, LabelGroupSet, NoLabels};

pub mod callback;
pub mod counter;
pub mod created;
pub mod exemplar;
pub mod gauge;
pub mod group;
pub mod histogram;
pub mod info;
pub mod name;
mod sparse;
pub mod state_set;
#[cfg(feature = "thread-local")]
pub mod thread_local;

/// Defines a metric
pub trait MetricType: Default {
    /// Some metrics require additional metadata
    type Metadata: Sized;
}

/// A shared ref to an individual metric value.
///
/// As the name implies, it might hold a lock (only applicable to sparse metric vecs, but this is not guaranteed behaviour).
///
/// # Deadlocks
/// Do not hold onto this guard while calling other methods on the same metric vec.
/// For sparse metric vecs, calling [`MetricVec::remove_metric`], or creating a new metric in the same shard,
/// while this guard is alive can deadlock.
pub struct MetricLockGuard<'a, M: MetricType>(MetricLockGuardRepr<'a, M>, &'a M::Metadata);

enum MetricLockGuardRepr<'a, M> {
    Dense(&'a M),
    Sparse(sparse::SparseLockGuard<'a, M>),
}

impl<M: MetricType> Deref for MetricLockGuard<'_, M> {
    type Target = M;

    fn deref(&self) -> &Self::Target {
        match self.0 {
            MetricLockGuardRepr::Dense(d) => d,
            MetricLockGuardRepr::Sparse(ref s) => s,
        }
    }
}

impl<M: MetricType> MetricLockGuard<'_, M> {
    pub fn metadata(&self) -> &M::Metadata {
        self.1
    }
}

/// A unique ref to an individual metric value
pub struct MetricMut<'a, M: MetricType>(&'a mut M, &'a M::Metadata);

impl<M: MetricType> Deref for MetricMut<'_, M> {
    type Target = M;

    fn deref(&self) -> &Self::Target {
        self.0
    }
}

impl<M: MetricType> DerefMut for MetricMut<'_, M> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0
    }
}

impl<M: MetricType> MetricMut<'_, M> {
    pub fn metadata(&self) -> &M::Metadata {
        self.1
    }
}

/// A single metric value.
pub struct Metric<M: MetricType> {
    metric: M,
    metadata: M::Metadata,
}

/// Multiple metric values, keyed by [`LabelGroup`]
///
/// # Note
///
/// The internal representation of the metric vec can either be 'dense' or 'sparse'.
/// We will try to pick the most sensible representation unless you
/// specify with one of the `dense_*` or `sparse_*` methods.
///
/// The default representation is not considered stable, and will change in future if
/// it is measured beneficial for performance or memory usage.
///
/// ## Dense
///
/// Dense metric vecs are represented as a single `Vec<_>` with lazily initiated cells.
/// The vec is pre-allocated to match the [`LabelGroupSet::cardinality`].
/// Each cell is [`CachePadded`] to improve performance, but induces higher memory overhead.
///
/// The [`MetricVec::remove_metric`] API does not work with dense representations as it introduced too much performance overhead.
/// Since removal would not reduce memory usage of a dense metric anyway, I do not consider if a priority to support. I suggest switching to
/// a sparse representation if this is necessary for your use case.
/// Please open an issue if you absolutely need removal paired with the dense repr metric vec.
///
/// This is currently the default if the label set cardinality is <= 1024
///
/// ## Sparse
///
/// Sparse metric vecs are represented as a sharded hashmap. Because the implementation makes use of [`RwLock`](parking_lot::RwLock)s, it does have
/// slower performance compared to the dense representation.
///
/// Currently the number of shards used is taken as the number of CPU cores, multiplied by 4 and rounded up to the next power of 2.
/// This was chosen based on [`dashmap`](https://docs.rs/dashmap/latest/src/dashmap/lib.rs.html#66-71), which is used to reduce lock contention
/// on each shard. This is not considered stable.
///
/// This is currently the default if the label set cardinality is > 1024, or unbounded.
pub struct MetricVec<M: MetricType, L: LabelGroupSet> {
    metrics: VecInner<L::Unique, M>,
    metadata: M::Metadata,
    label_set: L,
}

enum VecInner<U: Hash + Eq, M: MetricType> {
    Dense(Box<[CachePadded<OnceLock<M>>]>),
    Sparse(sparse::ShardedMap<U, M>),
}

impl<M: MetricType> Metric<M>
where
    M::Metadata: Default,
{
    /// Create a new metric
    pub fn new() -> Self {
        Self::with_metadata(<M::Metadata>::default())
    }
}

impl<M: MetricType> Metric<M> {
    /// Create a new metric with the given metadata
    pub fn with_metadata(metadata: M::Metadata) -> Self {
        Self { metric: M::default(), metadata }
    }

    /// Get a ref to the metric
    pub fn get_metric(&self) -> MetricLockGuard<'_, M> {
        MetricLockGuard(MetricLockGuardRepr::Dense(&self.metric), &self.metadata)
    }

    /// Get a mut ref to the metric
    pub fn get_metric_mut(&mut self) -> MetricMut<'_, M> {
        MetricMut(&mut self.metric, &self.metadata)
    }
}

fn new_dense<M: MetricType>(c: usize) -> Box<[CachePadded<OnceLock<M>>]> {
    let mut vec = Vec::with_capacity(c);
    vec.resize_with(c, CachePadded::<OnceLock<M>>::default);
    vec.into_boxed_slice()
}

// if cardinality is greater than this, then metric vecs are allocated sparsely by default.
const DEFAULT_MAX_DENSE: usize = 1024;

impl<M: MetricType, L: LabelGroupSet + Default> MetricVec<M, L> {
    /// Create a new metric vec with the given label set and metric metadata
    pub fn with_metadata(metadata: M::Metadata) -> Self {
        Self::with_label_set_and_metadata(L::default(), metadata)
    }

    /// Create a new dense metric vec. Useful if you need to force a dense allocation for high performance and you are ok with the memory usage.
    pub fn dense_with_metadata(metadata: M::Metadata) -> Self {
        Self::dense_with_label_set_and_metadata(L::default(), metadata)
    }

    /// Create a new sparse metric vec. Useful if you have a fixed cardinality vec but the cardinality is quite high
    pub fn sparse_with_metadata(metadata: M::Metadata) -> Self {
        Self::sparse_with_label_set_and_metadata(L::default(), metadata)
    }
}

impl<M: MetricType, L: LabelGroupSet> MetricVec<M, L>
where
    M::Metadata: Default,
{
    /// Create a new metric vec with the given label set and metric metadata
    pub fn with_label_set(label_set: L) -> Self {
        Self::with_label_set_and_metadata(label_set, <M::Metadata>::default())
    }

    /// Create a new dense metric vec. Useful if you need to force a dense allocation for high performance and you are ok with the memory usage.
    pub fn dense_with_label_set(label_set: L) -> Self {
        Self::dense_with_label_set_and_metadata(label_set, <M::Metadata>::default())
    }

    /// Create a new sparse metric vec. Useful if you have a fixed cardinality vec but the cardinality is quite high
    pub fn sparse_with_label_set(label_set: L) -> Self {
        Self::sparse_with_label_set_and_metadata(label_set, <M::Metadata>::default())
    }
}

impl<M: MetricType, L: LabelGroupSet + Default> MetricVec<M, L>
where
    M::Metadata: Default,
{
    /// Create a new metric vec with the given label set and metric metadata
    pub fn new() -> Self {
        Self::with_label_set_and_metadata(L::default(), <M::Metadata>::default())
    }

    /// Create a new dense metric vec. Useful if you need to force a dense allocation for high performance and you are ok with the memory usage.
    pub fn dense() -> Self {
        Self::dense_with_label_set_and_metadata(L::default(), <M::Metadata>::default())
    }

    /// Create a new sparse metric vec. Useful if you have a fixed cardinality vec but the cardinality is quite high
    pub fn sparse() -> Self {
        Self::sparse_with_label_set_and_metadata(L::default(), <M::Metadata>::default())
    }
}

impl<M: MetricType, L: LabelGroupSet + Default> Default for MetricVec<M, L>
where
    M::Metadata: Default,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<M: MetricType> Default for Metric<M>
where
    M::Metadata: Default,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<M: MetricType, U: Hash + Eq + Copy> VecInner<U, M> {
    fn get_metric(&self, id: LabelIdInner<U>) -> MetricLockGuardRepr<'_, M> {
        match self {
            VecInner::Dense(metrics) => {
                let m = metrics[id.hash as usize].get_or_init(M::default);
                MetricLockGuardRepr::Dense(m)
            }
            VecInner::Sparse(metrics) => MetricLockGuardRepr::Sparse(metrics.get_metric(id)),
        }
    }

    fn find_metric(&self, id: LabelIdInner<U>) -> Option<MetricLockGuardRepr<'_, M>> {
        match self {
            VecInner::Dense(metrics) => metrics[id.hash as usize]
                .get()
                .map(MetricLockGuardRepr::Dense),
            VecInner::Sparse(metrics) => metrics.find_metric(id).map(MetricLockGuardRepr::Sparse),
        }
    }

    fn get_metric_mut(&mut self, id: LabelIdInner<U>) -> &mut M {
        match self {
            VecInner::Dense(metrics) => {
                let m = &mut metrics[id.hash as usize];
                if m.get_mut().is_none() {
                    *m = CachePadded::new(OnceLock::from(M::default()));
                }

                m.get_mut().unwrap()
            }
            VecInner::Sparse(metrics) => metrics.get_metric_mut(id),
        }
    }
}

impl<M: MetricType, L: LabelGroupSet> MetricVec<M, L> {
    /// Create a new metric vec with the given label set and metric metadata
    pub fn with_label_set_and_metadata(label_set: L, metadata: M::Metadata) -> Self {
        let metrics = match label_set.cardinality() {
            Some(c) if c <= DEFAULT_MAX_DENSE => VecInner::Dense(new_dense(c)),
            _ => VecInner::Sparse(sparse::ShardedMap::new()),
        };

        Self { metrics, metadata, label_set }
    }

    /// Create a new dense metric vec. Useful if you need to force a dense allocation for high performance and you are ok with the memory usage.
    ///
    /// # Panics
    /// Panics if the label set does not have a fixed cardinality.
    pub fn dense_with_label_set_and_metadata(label_set: L, metadata: M::Metadata) -> Self {
        let c = label_set
            .cardinality()
            .expect("Label group does not have a fixed cardinality.");

        Self {
            metrics: VecInner::Dense(new_dense(c)),
            metadata,
            label_set,
        }
    }

    /// Create a new sparse metric vec. Useful if you have a fixed cardinality vec but the cardinality is quite high
    pub fn sparse_with_label_set_and_metadata(label_set: L, metadata: M::Metadata) -> Self {
        Self {
            metrics: VecInner::Sparse(sparse::ShardedMap::new()),
            metadata,
            label_set,
        }
    }

    /// For dense metric-vecs, sometimes you might want to initialise all metric values to their initial state.
    /// This is intended to run once at startup.
    ///
    /// # Note
    /// This does nothing if the metric vec is not 'dense'.
    ///
    /// You can initialise specific metric labels with the [`get_metric`](MetricVec::get_metric) method.
    pub fn init_all_dense(&mut self) {
        if let VecInner::Dense(metrics) = &mut self.metrics {
            for m in metrics.iter_mut() {
                if m.get_mut().is_none() {
                    *m = CachePadded::new(OnceLock::from(M::default()));
                }
            }
        }
    }

    /// View the metric metadata
    pub fn metadata(&self) -> &M::Metadata {
        &self.metadata
    }

    /// Get an identifier for the specific metric identified by this label group
    ///
    /// # Panics
    /// Panics if the label group is not contained within the label set.
    pub fn with_labels(&self, label: L::Group<'_>) -> LabelId<L> {
        self.try_with_labels(label)
            .expect("label group was not contained within this label set")
    }

    /// Get an identifier for the specific metric identified by this label group
    ///
    /// # Errors
    /// Returns None if the label group is not contained within the label set.
    pub fn try_with_labels(&self, label: L::Group<'_>) -> Option<LabelId<L>> {
        let id = self.label_set.encode(label)?;
        Some(self.label_id(id))
    }

    /// Get an identifier for the specific metric identified by this label group,
    /// without adding new values to any dynamic label sets.
    ///
    /// Use this to read metrics without growing the label sets.
    ///
    /// # Errors
    /// Returns None if the label group is not contained within the label set.
    pub fn find_labels(&self, label: L::Group<'_>) -> Option<LabelId<L>> {
        let id = self.label_set.find(label)?;
        Some(self.label_id(id))
    }

    fn label_id(&self, id: L::Unique) -> LabelId<L> {
        let hash = match &self.metrics {
            VecInner::Dense(metrics) => {
                let index = self.label_set.encode_dense(id).expect("If the label set is fixed in cardinality, it must return a value here in the range of `0..cardinality`");
                debug_assert!(index < metrics.len());
                index as u64
            }
            VecInner::Sparse(metrics) => metrics.hasher.hash_one(id),
        };

        LabelId(LabelIdInner { id, hash })
    }

    /// Get the individual metric at the given identifier, creating it if it does not exist yet.
    ///
    /// See [`MetricLockGuard`] for the deadlock hazards of holding onto the returned guard.
    ///
    /// # Panics
    /// Can panic or cause strange behaviour if the label ID comes from a different metric family.
    pub fn get_metric(&self, id: LabelId<L>) -> MetricLockGuard<'_, M> {
        MetricLockGuard(self.metrics.get_metric(id.0), &self.metadata)
    }

    /// Get the individual metric at the given identifier, if it exists.
    ///
    /// Unlike [`MetricVec::get_metric`], this does not create the metric.
    ///
    /// See [`MetricLockGuard`] for the deadlock hazards of holding onto the returned guard.
    ///
    /// # Panics
    /// Can panic or cause strange behaviour if the label ID comes from a different metric family.
    pub fn find_metric(&self, id: LabelId<L>) -> Option<MetricLockGuard<'_, M>> {
        Some(MetricLockGuard(
            self.metrics.find_metric(id.0)?,
            &self.metadata,
        ))
    }

    /// Returns true if metrics can be removed from this metric vec with [`MetricVec::remove_metric`].
    ///
    /// Only 'sparse' metric vecs support removal.
    pub fn supports_removal(&self) -> bool {
        matches!(self.metrics, VecInner::Sparse(_))
    }

    /// Remove the metric with the given label, returning it's inner state.
    ///
    /// # Note
    /// 'dense' metrics cannot be removed, and will always return None.
    /// Use [`MetricVec::supports_removal`] to tell the difference between this and the metric not existing.
    /// If you need to support removal with a fixed-cardinality label set, use
    /// one of the sparse constructors.
    ///
    /// Use [`MetricVec::find_labels`] to get the label ID, so that removing a metric does not add values to dynamic label sets.
    ///
    /// # Panics
    /// Can panic or cause strange behaviour if the label ID comes from a different metric family.
    pub fn remove_metric(&self, id: LabelId<L>) -> Option<M> {
        match &self.metrics {
            VecInner::Dense(_) => None,
            VecInner::Sparse(metrics) => metrics.remove_metric(id.0),
        }
    }

    /// Get the individual metric at the given identifier.
    ///
    /// # Panics
    /// Can panic or cause strange behaviour if the label ID comes from a different metric family.
    pub fn get_metric_mut(&mut self, id: LabelId<L>) -> MetricMut<'_, M> {
        MetricMut(self.metrics.get_metric_mut(id.0), &self.metadata)
    }

    /// Inspect the current cardinality of this metric-vec, returning the lower bound and the upper bound if known
    pub fn get_cardinality(&self) -> (usize, Option<usize>) {
        match &self.metrics {
            VecInner::Dense(x) => (
                x.iter().filter(|x| x.get().is_some()).count(),
                Some(x.len()),
            ),
            VecInner::Sparse(x) => (x.get_cardinality(), self.label_set.cardinality()),
        }
    }

    /// Borrow the label set values
    pub fn get_label_set(&self) -> &L {
        &self.label_set
    }
}

/// A metric state that can be written into any [`Encoding`].
pub trait MetricEncoding: MetricType {
    /// The type of the metric family this metric belongs to
    const KIND: MetricKind;

    /// Write the current value of this metric
    fn collect_into<E: Encoding>(
        &self,
        metadata: &Self::Metadata,
        labels: impl LabelGroup,
        name: impl MetricNameEncoder,
        enc: &mut E,
    ) -> Result<(), E::Err>;
}

/// A metric family, such as a [`Metric`] or [`MetricVec`], that can be written into any [`Encoding`].
pub trait MetricFamilyEncoding {
    /// The family kind, when known. Used by derives to validate unit conventions.
    const KIND: Option<MetricKind> = None;

    /// Write the family header and all samples of this metric family, with an optional unit.
    fn collect_family_into<E: Encoding>(
        &self,
        name: impl MetricNameEncoder,
        meta: FamilyMeta<'_>,
        enc: &mut E,
    ) -> Result<(), E::Err>;
}

impl<M: MetricFamilyEncoding> MetricFamilyEncoding for Option<M> {
    const KIND: Option<MetricKind> = M::KIND;

    fn collect_family_into<E: Encoding>(
        &self,
        name: impl MetricNameEncoder,
        meta: FamilyMeta<'_>,
        enc: &mut E,
    ) -> Result<(), E::Err> {
        if let Some(this) = self {
            this.collect_family_into(name, meta, enc)?;
        }
        Ok(())
    }
}

impl<M: MetricEncoding> MetricFamilyEncoding for Metric<M> {
    const KIND: Option<MetricKind> = Some(M::KIND);

    fn collect_family_into<E: Encoding>(
        &self,
        name: impl MetricNameEncoder,
        meta: FamilyMeta<'_>,
        enc: &mut E,
    ) -> Result<(), E::Err> {
        enc.write_family(&name, M::KIND, meta)?;
        self.metric
            .collect_into(&self.metadata, NoLabels, name, enc)
    }
}

impl<M: MetricEncoding, L: LabelGroupSet> MetricFamilyEncoding for MetricVec<M, L> {
    const KIND: Option<MetricKind> = Some(M::KIND);

    fn collect_family_into<E: Encoding>(
        &self,
        name: impl MetricNameEncoder,
        meta: FamilyMeta<'_>,
        enc: &mut E,
    ) -> Result<(), E::Err> {
        enc.write_family(&name, M::KIND, meta)?;
        self.try_for_each(|labels, metric| metric.collect_into(&self.metadata, labels, &name, enc))
    }
}

impl<M: MetricType, L: LabelGroupSet> MetricVec<M, L> {
    /// Visit every metric in this vec that has been created, along with its labels.
    ///
    /// Stops at, and returns, the first error returned by `f`.
    ///
    /// # Deadlocks
    /// For sparse metric vecs, the lock for a group of metrics is held while they are visited.
    /// Do not access this vec from inside `f`, including through readers such as `get`,
    /// `sample`, `find_metric` or collection. A waiting writer can make even a recursive
    /// read lock deadlock.
    pub fn try_for_each<E>(&self, mut f: impl FnMut(L::Group<'_>, &M) -> Result<(), E>) -> Result<(), E> {
        match &self.metrics {
            VecInner::Dense(m) => {
                for (index, value) in m.iter().enumerate() {
                    if let Some(value) = value.get() {
                        f(self.label_set.decode_dense(index), value)?;
                    }
                }
            }
            VecInner::Sparse(m) => {
                for shard in &m.shards {
                    for (k, v) in shard.read().iter() {
                        f(self.label_set.decode(k), v)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// A view of this metric vec that encodes part of each metric as its own metric family.
    ///
    /// This is useful for metrics that are made of other metrics. For instance, a pair of counters
    /// that track how many connections were opened and closed, from which the number of open connections
    /// can be calculated:
    ///
    /// ```
    /// use measured::label::StaticLabelSet;
    /// use measured::metric::counter::CounterState;
    /// use measured::metric::group::{Encoding, FamilyMeta};
    /// use measured::metric::name::MetricName;
    /// use measured::metric::{MetricFamilyEncoding, MetricType, MetricVec};
    /// use measured::{FixedCardinalityLabel, MetricGroup};
    /// use measured_prometheus_text::BufferedTextEncoder;
    ///
    /// #[derive(Default)]
    /// struct ConnectionsState {
    ///     opened: CounterState,
    ///     closed: CounterState,
    /// }
    ///
    /// impl MetricType for ConnectionsState {
    ///     type Metadata = ();
    /// }
    ///
    /// #[derive(FixedCardinalityLabel, Clone, Copy)]
    /// #[label(singleton = "protocol")]
    /// enum Protocol {
    ///     Tcp,
    ///     Http,
    /// }
    ///
    /// #[derive(Default)]
    /// struct Connections(MetricVec<ConnectionsState, StaticLabelSet<Protocol>>);
    ///
    /// impl<E: Encoding> MetricGroup<E> for Connections {
    ///     fn collect_group_into(&self, enc: &mut E) -> Result<(), E::Err> {
    ///         const CLOSED: &MetricName = MetricName::from_str("connections_closed_total");
    ///         const OPENED: &MetricName = MetricName::from_str("connections_opened_total");
    ///
    ///         // These relaxed loads are independent, not a transactional snapshot.
    ///         self.0
    ///             .project(|m| &m.closed)
    ///             .collect_family_into(CLOSED, FamilyMeta::new(), enc)?;
    ///         self.0
    ///             .project(|m| &m.opened)
    ///             .collect_family_into(OPENED, FamilyMeta::new(), enc)
    ///     }
    /// }
    ///
    /// let connections = Connections::default();
    /// let tcp = connections
    ///     .0
    ///     .get_metric(connections.0.with_labels(Protocol::Tcp));
    /// tcp.opened.inc_by(3);
    /// tcp.closed.inc();
    /// drop(tcp);
    ///
    /// let mut enc = BufferedTextEncoder::new();
    /// connections.collect_group_into(&mut enc).unwrap();
    /// assert_eq!(
    ///     enc.finish(),
    ///     "# TYPE connections_closed_total counter\n\
    ///      connections_closed_total{protocol=\"tcp\"} 1\n\
    ///      \n\
    ///      ## TYPE connections_opened_total counter\n\
    ///      connections_opened_total{protocol=\"tcp\"} 3\n",
    /// );
    /// ```
    pub fn project<N, F>(&self, project: F) -> Projection<'_, M, L, F>
    where
        F: Fn(&M) -> &N,
    {
        Projection { vec: self, project }
    }
}

/// A view of a [`MetricVec`] that encodes part of each metric. See [`MetricVec::project`].
pub struct Projection<'a, M: MetricType, L: LabelGroupSet, F> {
    vec: &'a MetricVec<M, L>,
    project: F,
}

impl<M, L, N, F> MetricFamilyEncoding for Projection<'_, M, L, F>
where
    M: MetricType,
    L: LabelGroupSet,
    N: MetricEncoding<Metadata = M::Metadata>,
    F: Fn(&M) -> &N,
{
    const KIND: Option<MetricKind> = Some(N::KIND);

    fn collect_family_into<E: Encoding>(
        &self,
        name: impl MetricNameEncoder,
        meta: FamilyMeta<'_>,
        enc: &mut E,
    ) -> Result<(), E::Err> {
        enc.write_family(&name, N::KIND, meta)?;
        self.vec
            .try_for_each(|labels, metric| (self.project)(metric).collect_into(&self.vec.metadata, labels, &name, enc))
    }
}

pub struct LabelId<L: LabelGroupSet>(LabelIdInner<L::Unique>);

#[derive(Clone, Copy)]
pub(crate) struct LabelIdInner<U> {
    id: U,
    hash: u64,
}

impl<L: LabelGroupSet> Clone for LabelId<L> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<L: LabelGroupSet> Copy for LabelId<L> {}
impl<L: LabelGroupSet> PartialEq for LabelId<L> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl<L: LabelGroupSet> Eq for LabelId<L> {}
impl<L: Hash + Eq> PartialEq for LabelIdInner<L> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl<L: Hash + Eq> Eq for LabelIdInner<L> {}

#[cfg(test)]
mod tests {
    use crate::{CounterVec, FixedCardinalityLabel, LabelGroup};

    #[derive(Clone, Copy, PartialEq, Debug, LabelGroup)]
    #[label(crate = crate, set = ErrorsSet)]
    struct Error {
        kind: ErrorKind,
    }

    #[derive(Clone, Copy, PartialEq, Debug, Hash, Eq, FixedCardinalityLabel)]
    #[label(crate = crate)]
    enum ErrorKind {
        User,
        Internal,
        Network,
    }

    #[test]
    fn cardinality_counts_series_not_updates() {
        for errors in [CounterVec::<ErrorsSet>::dense(), CounterVec::sparse()] {
            assert_eq!(errors.get_cardinality(), (0, Some(3)));
            for _ in 0..3 {
                errors.inc(Error { kind: ErrorKind::Internal });
            }
            assert_eq!(errors.get_cardinality(), (1, Some(3)));
            errors.inc(Error { kind: ErrorKind::User });
            assert_eq!(errors.get_cardinality(), (2, Some(3)));
        }
    }

    #[test]
    fn remove() {
        let errors = CounterVec::<ErrorsSet>::sparse();

        errors.inc_by(Error { kind: ErrorKind::Internal }, 3);
        errors.inc(Error { kind: ErrorKind::User });
        assert_eq!(errors.get_cardinality(), (2, Some(3)));
        let user_errors = errors
            .remove_metric(errors.with_labels(Error { kind: ErrorKind::User }))
            .unwrap();

        assert_eq!(errors.get_cardinality(), (1, Some(3)));
        assert_eq!(user_errors.get(), 1);
        assert_eq!(errors.get(Error { kind: ErrorKind::Internal }), 3);
        assert_eq!(errors.get(Error { kind: ErrorKind::User }), 0);
        assert!(
            errors
                .remove_metric(errors.with_labels(Error { kind: ErrorKind::User }))
                .is_none()
        );
    }

    #[cfg(feature = "lasso")]
    #[derive(Clone, Copy, PartialEq, Debug, measured_derive::LabelGroup)]
    #[label(crate = crate, set = ErrorsSet2)]
    struct Error2<'a> {
        kind: ErrorKind,
        #[label(dynamic_with = lasso::ThreadedRodeo, default)]
        user: &'a str,
    }

    #[cfg(feature = "lasso")]
    #[test]
    fn dynamic_series_keep_independent_values_and_can_be_removed() {
        use crate::GaugeVec;

        let set = GaugeVec::with_label_set(ErrorsSet2::default());

        let names = ["alice", "bob", "carol"];

        let error_kinds = [ErrorKind::User, ErrorKind::Internal, ErrorKind::Network];

        for (index, kind) in error_kinds.into_iter().enumerate() {
            for name in names {
                let error = Error2 { kind, user: name };
                set.inc_by(error, index as i64 + 1);
            }
        }
        assert_eq!(set.get_cardinality(), (9, None));
        for (index, kind) in error_kinds.into_iter().enumerate() {
            for name in names {
                let error = Error2 { kind, user: name };
                set.inc_by(error, 2);
                assert_eq!(set.get(error), index as i64 + 3);
            }
        }

        for (index, kind) in error_kinds.into_iter().enumerate() {
            for name in names {
                let error = Error2 { kind, user: name };
                let label = set.find_labels(error).unwrap();
                assert_eq!(set.remove_metric(label).unwrap().get(), index as i64 + 3);
                assert!(set.find_metric(label).is_none());
                assert_eq!(set.get(error), 0);
            }
        }
        assert_eq!(set.get_cardinality(), (0, None));
    }
}

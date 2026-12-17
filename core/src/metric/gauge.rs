//! All things gauges. See [`Gauge`]

use core::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use super::group::{Encoding, MetricKind};
use super::name::MetricNameEncoder;
use super::{MetricEncoding, MetricLockGuard, MetricMut, MetricType};
use crate::label::LabelGroupSet;
use crate::{FloatGauge, FloatGaugeVec, Gauge, GaugeVec, LabelGroup};

#[derive(Default)]
/// The internal state that is used by [`Gauge`] and [`GaugeVec`]
pub struct GaugeState {
    count: AtomicI64,
}

impl GaugeState {
    /// Create a new gauge state with the given initial value
    pub fn new(value: i64) -> Self {
        Self { count: AtomicI64::new(value) }
    }

    /// Get the current gauge value
    pub fn get(&self) -> i64 {
        self.count.load(Ordering::Relaxed)
    }
}

/// A reference to a specific gauge.
pub type GaugeLockGuard<'a> = MetricLockGuard<'a, GaugeState>;

/// A mut reference to a specific gauge.
pub type GaugeMut<'a> = MetricMut<'a, GaugeState>;

impl Gauge {
    /// Increment the gauge value by 1
    pub fn inc(&self) {
        self.get_metric().inc()
    }

    /// Increment the gauge value by `x`
    pub fn inc_by(&self, x: i64) {
        self.get_metric().inc_by(x)
    }

    /// Decrement the gauge value by 1
    pub fn dec(&self) {
        self.get_metric().dec()
    }

    /// Decrement the gauge value by `x`
    pub fn dec_by(&self, x: i64) {
        self.get_metric().dec_by(x)
    }

    /// Set the gauge value to `x`
    pub fn set(&self, x: i64) {
        self.get_metric().set(x)
    }

    /// Increment the gauge value by 1
    pub fn inc_mut(&mut self) {
        self.get_metric_mut().inc()
    }

    /// Increment the gauge value by `x`
    pub fn inc_by_mut(&mut self, x: i64) {
        self.get_metric_mut().inc_by(x)
    }

    /// Decrement the gauge value by 1
    pub fn dec_mut(&mut self) {
        self.get_metric_mut().dec()
    }

    /// Decrement the gauge value by `x`
    pub fn dec_by_mut(&mut self, x: i64) {
        self.get_metric_mut().dec_by(x)
    }

    /// Set the gauge value to `x`
    pub fn set_mut(&mut self, x: i64) {
        self.get_metric_mut().set(x)
    }

    /// Get the current gauge value
    pub fn get(&self) -> i64 {
        self.get_metric().get()
    }
}

impl GaugeLockGuard<'_> {
    /// Increment the gauge value by 1
    pub fn inc(self) {
        self.count
            .fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }

    /// Increment the gauge value by `x`
    pub fn inc_by(self, x: i64) {
        self.count
            .fetch_add(x, core::sync::atomic::Ordering::Relaxed);
    }

    /// Decrement the gauge value by 1
    pub fn dec(self) {
        self.count
            .fetch_sub(1, core::sync::atomic::Ordering::Relaxed);
    }

    /// Decrement the gauge value by `x`
    pub fn dec_by(self, x: i64) {
        self.count
            .fetch_sub(x, core::sync::atomic::Ordering::Relaxed);
    }

    /// Set the gauge value to `x`
    pub fn set(self, x: i64) {
        self.count.store(x, core::sync::atomic::Ordering::Relaxed);
    }
}

impl GaugeMut<'_> {
    /// Increment the gauge value by 1
    pub fn inc(self) {
        self.inc_by(1);
    }

    /// Increment the gauge value by `x`. Wraps on overflow, like the atomic methods
    pub fn inc_by(mut self, x: i64) {
        let count = self.count.get_mut();
        *count = count.wrapping_add(x);
    }

    /// Decrement the gauge value by 1
    pub fn dec(self) {
        self.dec_by(1);
    }

    /// Decrement the gauge value by `x`. Wraps on overflow, like the atomic methods
    pub fn dec_by(mut self, x: i64) {
        let count = self.count.get_mut();
        *count = count.wrapping_sub(x);
    }

    /// Set the gauge value to `x`
    pub fn set(mut self, x: i64) {
        *self.count.get_mut() = x;
    }
}

impl<L: LabelGroupSet> GaugeVec<L> {
    /// Increment the gauge value by 1, keyed by the label group
    pub fn inc(&self, label: L::Group<'_>) {
        self.get_metric(self.with_labels(label)).inc();
    }

    /// Increment the gauge value by `y`, keyed by the label group
    pub fn inc_by(&self, label: L::Group<'_>, y: i64) {
        self.get_metric(self.with_labels(label)).inc_by(y);
    }

    /// Decrement the gauge value by 1, keyed by the label group
    pub fn dec(&self, label: L::Group<'_>) {
        self.get_metric(self.with_labels(label)).dec();
    }

    /// Decrement the gauge value by `y`, keyed by the label group
    pub fn dec_by(&self, label: L::Group<'_>, y: i64) {
        self.get_metric(self.with_labels(label)).dec_by(y);
    }

    /// Set the gauge value to `y`, keyed by the label group
    pub fn set(&self, label: L::Group<'_>, y: i64) {
        self.get_metric(self.with_labels(label)).set(y);
    }

    /// Increment the gauge value by 1, keyed by the label group
    pub fn inc_mut(&mut self, label: L::Group<'_>) {
        self.get_metric_mut(self.with_labels(label)).inc();
    }

    /// Increment the gauge value by `y`, keyed by the label group
    pub fn inc_by_mut(&mut self, label: L::Group<'_>, y: i64) {
        self.get_metric_mut(self.with_labels(label)).inc_by(y);
    }

    /// Decrement the gauge value by 1, keyed by the label group
    pub fn dec_mut(&mut self, label: L::Group<'_>) {
        self.get_metric_mut(self.with_labels(label)).dec();
    }

    /// Decrement the gauge value by `y`, keyed by the label group
    pub fn dec_by_mut(&mut self, label: L::Group<'_>, y: i64) {
        self.get_metric_mut(self.with_labels(label)).dec_by(y);
    }

    /// Set the gauge value to `y`, keyed by the label group
    pub fn set_mut(&mut self, label: L::Group<'_>, y: i64) {
        self.get_metric_mut(self.with_labels(label)).set(y);
    }

    /// Get the gauge value for the label group. Returns 0 if the gauge has not been used yet.
    ///
    /// This does not create a new gauge for the label group, or add its values to dynamic label sets.
    pub fn get(&self, label: L::Group<'_>) -> i64 {
        self.find_labels(label)
            .and_then(|id| self.find_metric(id))
            .map_or(0, |m| m.get())
    }
}

impl MetricType for GaugeState {
    /// [`Gauge`]s require no additional metadata
    type Metadata = ();
}

#[derive(Default)]
/// The internal state that is used by [`FloatGauge`] and [`FloatGaugeVec`]
pub struct FloatGaugeState {
    count: AtomicF64,
}

impl FloatGaugeState {
    /// Create a new gauge state with the given initial value
    pub fn new(value: f64) -> Self {
        Self { count: AtomicF64::new(value) }
    }

    /// Get the current gauge value
    pub fn get(&self) -> f64 {
        self.count.get()
    }
}

/// A reference to a specific gauge.
pub type FloatGaugeLockGuard<'a> = MetricLockGuard<'a, FloatGaugeState>;

/// A mut reference to a specific gauge.
pub type FloatGaugeMut<'a> = MetricMut<'a, FloatGaugeState>;

impl FloatGauge {
    /// Increment the gauge value by 1
    pub fn inc(&self) {
        self.get_metric().inc()
    }

    /// Increment the gauge value by `x`
    pub fn inc_by(&self, x: f64) {
        self.get_metric().inc_by(x)
    }

    /// Decrement the gauge value by 1
    pub fn dec(&self) {
        self.get_metric().dec()
    }

    /// Decrement the gauge value by `x`
    pub fn dec_by(&self, x: f64) {
        self.get_metric().dec_by(x)
    }

    /// Set the gauge value to `x`
    pub fn set(&self, x: f64) {
        self.get_metric().set(x)
    }

    /// Increment the gauge value by 1
    pub fn inc_mut(&mut self) {
        self.get_metric_mut().inc()
    }

    /// Increment the gauge value by `x`
    pub fn inc_by_mut(&mut self, x: f64) {
        self.get_metric_mut().inc_by(x)
    }

    /// Decrement the gauge value by 1
    pub fn dec_mut(&mut self) {
        self.get_metric_mut().dec()
    }

    /// Decrement the gauge value by `x`
    pub fn dec_by_mut(&mut self, x: f64) {
        self.get_metric_mut().dec_by(x)
    }

    /// Set the gauge value to `x`
    pub fn set_mut(&mut self, x: f64) {
        self.get_metric_mut().set(x)
    }

    /// Get the current gauge value
    pub fn get(&self) -> f64 {
        self.get_metric().get()
    }
}

impl FloatGaugeLockGuard<'_> {
    /// Increment the gauge value by 1
    pub fn inc(self) {
        self.count.inc_by(1.0);
    }

    /// Increment the gauge value by `x`
    pub fn inc_by(self, x: f64) {
        self.count.inc_by(x);
    }

    /// Decrement the gauge value by 1
    pub fn dec(self) {
        self.count.dec_by(1.0);
    }

    /// Decrement the gauge value by `x`
    pub fn dec_by(self, x: f64) {
        self.count.dec_by(x);
    }

    /// Set the gauge value to `x`
    pub fn set(self, x: f64) {
        self.count.set(x);
    }
}

impl FloatGaugeMut<'_> {
    /// Increment the gauge value by 1
    pub fn inc(mut self) {
        let x = self.count.get_ex() + 1.0;
        self.count.set_mut(x);
    }

    /// Increment the gauge value by `x`
    pub fn inc_by(mut self, x: f64) {
        let x = self.count.get_ex() + x;
        self.count.set_mut(x);
    }

    /// Decrement the gauge value by 1
    pub fn dec(mut self) {
        let x = self.count.get_ex() - 1.0;
        self.count.set_mut(x);
    }

    /// Decrement the gauge value by `x`
    pub fn dec_by(mut self, x: f64) {
        let x = self.count.get_ex() - x;
        self.count.set_mut(x);
    }

    /// Set the gauge value to `x`
    pub fn set(mut self, x: f64) {
        self.count.set_mut(x);
    }
}

impl<L: LabelGroupSet> FloatGaugeVec<L> {
    /// Increment the gauge value by 1, keyed by the label group
    pub fn inc(&self, label: L::Group<'_>) {
        self.get_metric(self.with_labels(label)).inc();
    }

    /// Increment the gauge value by `y`, keyed by the label group
    pub fn inc_by(&self, label: L::Group<'_>, y: f64) {
        self.get_metric(self.with_labels(label)).inc_by(y);
    }

    /// Decrement the gauge value by 1, keyed by the label group
    pub fn dec(&self, label: L::Group<'_>) {
        self.get_metric(self.with_labels(label)).dec();
    }

    /// Decrement the gauge value by `y`, keyed by the label group
    pub fn dec_by(&self, label: L::Group<'_>, y: f64) {
        self.get_metric(self.with_labels(label)).dec_by(y);
    }

    /// Set the gauge value to `y`, keyed by the label group
    pub fn set(&self, label: L::Group<'_>, y: f64) {
        self.get_metric(self.with_labels(label)).set(y);
    }

    /// Increment the gauge value by 1, keyed by the label group
    pub fn inc_mut(&mut self, label: L::Group<'_>) {
        self.get_metric_mut(self.with_labels(label)).inc();
    }

    /// Increment the gauge value by `y`, keyed by the label group
    pub fn inc_by_mut(&mut self, label: L::Group<'_>, y: f64) {
        self.get_metric_mut(self.with_labels(label)).inc_by(y);
    }

    /// Decrement the gauge value by 1, keyed by the label group
    pub fn dec_mut(&mut self, label: L::Group<'_>) {
        self.get_metric_mut(self.with_labels(label)).dec();
    }

    /// Decrement the gauge value by `y`, keyed by the label group
    pub fn dec_by_mut(&mut self, label: L::Group<'_>, y: f64) {
        self.get_metric_mut(self.with_labels(label)).dec_by(y);
    }

    /// Set the gauge value to `y`, keyed by the label group
    pub fn set_mut(&mut self, label: L::Group<'_>, y: f64) {
        self.get_metric_mut(self.with_labels(label)).set(y);
    }

    /// Get the gauge value for the label group. Returns 0 if the gauge has not been used yet.
    ///
    /// This does not create a new gauge for the label group, or add its values to dynamic label sets.
    pub fn get(&self, label: L::Group<'_>) -> f64 {
        self.find_labels(label)
            .and_then(|id| self.find_metric(id))
            .map_or(0.0, |m| m.get())
    }
}

impl MetricType for FloatGaugeState {
    /// [`Gauge`]s require no additional metadata
    type Metadata = ();
}

/// A atomic float.
#[derive(Debug, Default)]
pub(crate) struct AtomicF64 {
    inner: AtomicU64,
}

impl AtomicF64 {
    #[allow(clippy::declare_interior_mutable_const)]
    pub(crate) const ZERO: Self = Self { inner: AtomicU64::new(0) };

    pub(crate) fn new(val: f64) -> AtomicF64 {
        AtomicF64 { inner: AtomicU64::new(val.to_bits()) }
    }

    #[inline]
    pub(crate) fn set(&self, val: f64) {
        self.inner.store(val.to_bits(), Ordering::Relaxed);
    }

    #[inline]
    pub(crate) fn get(&self) -> f64 {
        f64::from_bits(self.inner.load(Ordering::Relaxed))
    }

    #[inline]
    pub(crate) fn get_ex(&mut self) -> f64 {
        f64::from_bits(*self.inner.get_mut())
    }

    #[inline]
    pub(crate) fn set_mut(&mut self, f: f64) {
        *self.inner.get_mut() = f.to_bits();
    }

    #[inline]
    pub(crate) fn inc_by(&self, delta: f64) {
        loop {
            let current = self.inner.load(Ordering::Acquire);
            let new = f64::from_bits(current) + delta;
            let result = self
                .inner
                .compare_exchange_weak(current, new.to_bits(), Ordering::Release, Ordering::Relaxed);
            if result.is_ok() {
                return;
            }
        }
    }

    #[inline]
    pub(crate) fn inc_by_relaxed(&self, delta: f64) {
        self.inner
            .update(Ordering::Relaxed, Ordering::Relaxed, |bits| {
                (f64::from_bits(bits) + delta).to_bits()
            });
    }

    #[inline]
    pub(crate) fn dec_by(&self, delta: f64) {
        self.inc_by(-delta);
    }
}

impl MetricEncoding for GaugeState {
    const KIND: MetricKind = MetricKind::Gauge;

    fn collect_into<E: Encoding>(
        &self,
        _: &(),
        labels: impl LabelGroup,
        name: impl MetricNameEncoder,
        enc: &mut E,
    ) -> Result<(), E::Err> {
        enc.write_gauge(name, labels, self.get())
    }
}

impl MetricEncoding for FloatGaugeState {
    const KIND: MetricKind = MetricKind::Gauge;

    fn collect_into<E: Encoding>(
        &self,
        _: &(),
        labels: impl LabelGroup,
        name: impl MetricNameEncoder,
        enc: &mut E,
    ) -> Result<(), E::Err> {
        enc.write_float_gauge(name, labels, self.get())
    }
}

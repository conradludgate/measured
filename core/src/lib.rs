//! # Measured. A low-overhead prometheus/metrics crate for measuring your application statistics.
//!
//! Start with the [tutorial](docs::tutorial), follow a [how-to guide](docs::how_to),
//! consult the [reference](docs::reference), or read the [explanation](docs::explanation).
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(docsrs, doc(auto_cfg))]
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation
)]

extern crate alloc;

use metric::counter::CounterState;
use metric::gauge::{FloatGaugeState, GaugeState};
use metric::histogram::HistogramState;
use metric::{Metric, MetricVec};

#[cfg(any(doc, test))]
pub mod docs;
pub mod label;
pub mod metric;

pub use label::FixedCardinalityLabel;
pub use label::group::LabelGroup;
/// Reexport of lasso when feature is enabled
#[cfg(feature = "lasso")]
pub use lasso;
/// Implement [`FixedCardinalityLabel`] on an `enum`
///
/// # Container attributes
///
/// * `rename_all = "..."` - rename all variants based on their variant name, supporting:
///     * `"UpperCamelCase"`
///     * `"lowerCamelCase"`
///     * `"snake_case"`
///     * `"kebab-case"`
///     * `"SHOUTY_SNAKE_CASE"`
///     * `"SHOUTY-KEBAB-CASE"`
///     * `"Title Case"`
///     * `"Train-Case"`
/// * `singleton = "..."` - This `FixedCardinalityLabel` on it's own represents a [`LabelGroup`]
///
/// # Variant attributes
///
/// * `rename = "..."` - Rename this variant.
///
/// # Outputs
///
/// * `impl FixedCardinalityLabel for T { ... }`
/// * `impl LabelValue for T { ... }`
/// * `impl LabelGroup for T { ... }`
///     - If `singleton` is specified
///
/// # Example
///
/// ## Basic
///
/// ```
/// #[derive(measured::FixedCardinalityLabel, Debug, Copy, Clone, PartialEq)]
/// enum Operation {
///     Create,
///     Update,
///     Delete,
///     DeleteAll,
/// }
///
/// use measured::label::FixedCardinalityLabel as _;
///
/// assert_eq!(Operation::cardinality(), 4, "Operation has 4 variants");
///
/// assert_eq!(Operation::Create.encode(), 0);
/// assert_eq!(Operation::Update.encode(), 1);
/// assert_eq!(Operation::Delete.encode(), 2);
/// assert_eq!(Operation::DeleteAll.encode(), 3);
///
/// assert_eq!(Operation::decode(0), Operation::Create);
/// assert_eq!(Operation::decode(1), Operation::Update);
/// assert_eq!(Operation::decode(2), Operation::Delete);
/// assert_eq!(Operation::decode(3), Operation::DeleteAll);
///
/// use measured::label::{LabelTestVisitor, LabelValue as _};
///
/// assert_eq!(Operation::Create.visit(LabelTestVisitor), "create");
/// assert_eq!(Operation::Update.visit(LabelTestVisitor), "update");
/// assert_eq!(Operation::Delete.visit(LabelTestVisitor), "delete");
/// assert_eq!(Operation::DeleteAll.visit(LabelTestVisitor), "delete_all");
/// ```
///
/// ## Integer values
///
/// ```
/// #[derive(measured::FixedCardinalityLabel, Debug, Copy, Clone, PartialEq)]
/// enum StatusCode {
///     Ok = 200,
///     ImATeapot = 418,
///     InternalServerError = 500,
/// }
///
/// use measured::label::FixedCardinalityLabel as _;
///
/// assert_eq!(StatusCode::cardinality(), 3, "StatusCode has 3 variants");
///
/// assert_eq!(StatusCode::Ok.encode(), 0);
/// assert_eq!(StatusCode::ImATeapot.encode(), 1);
/// assert_eq!(StatusCode::InternalServerError.encode(), 2);
///
/// assert_eq!(StatusCode::decode(0), StatusCode::Ok);
/// assert_eq!(StatusCode::decode(1), StatusCode::ImATeapot);
/// assert_eq!(StatusCode::decode(2), StatusCode::InternalServerError);
///
/// use measured::label::{LabelTestVisitor, LabelValue as _};
///
/// assert_eq!(StatusCode::Ok.visit(LabelTestVisitor), "200");
/// assert_eq!(StatusCode::ImATeapot.visit(LabelTestVisitor), "418");
/// assert_eq!(
///     StatusCode::InternalServerError.visit(LabelTestVisitor),
///     "500"
/// );
/// ```
///
/// ## Custom values
///
/// ```
/// #[derive(measured::FixedCardinalityLabel, Debug, Copy, Clone, PartialEq)]
/// #[label(rename_all = "SHOUTY-KEBAB-CASE")]
/// enum StatusCode {
///     #[label(rename = "a-okay")]
///     Ok,
///     ImATeapot,
///     InternalServerError,
/// }
///
/// use measured::label::{LabelTestVisitor, LabelValue as _};
///
/// assert_eq!(StatusCode::Ok.visit(LabelTestVisitor), "a-okay");
/// assert_eq!(StatusCode::ImATeapot.visit(LabelTestVisitor), "IM-A-TEAPOT");
/// assert_eq!(
///     StatusCode::InternalServerError.visit(LabelTestVisitor),
///     "INTERNAL-SERVER-ERROR"
/// );
/// ```
pub use measured_derive::FixedCardinalityLabel;
/// Implement [`LabelGroup`] on a `struct`
///
/// A [`LabelGroup`] is a collection of named [`LabelValue`](label::LabelValue)s. Additionally to the label group,
/// there is also a [`LabelGroupSet`](label::LabelGroupSet) that is created by this macro.
/// The set provides additional information needed to encode the values in the group.
///
/// # Container attributes
///
/// * `set = Ident` - The name that the corresponding [`LabelGroupSet`](label::LabelGroupSet) should take on. If omitted, no label set is generated, which is useful for labels that are only written directly, eg with an [`InfoMetric`].
///
/// # Field attributes
///
/// * `fixed` - The field type implements [`FixedCardinalityLabel`] (**implied**)
/// * `fixed_with = Type` - The field corresponds to a [`FixedCardinalitySet`](label::FixedCardinalitySet)
/// * `dynamic_with = Type` - The field corresponds to a [`DynamicLabelSet`](label::DynamicLabelSet)
/// * `default` - The generated [`LabelGroupSet`](label::LabelGroupSet) can default this field.
/// * `rename = "..."` - Rename this label.
///
/// Label names must be unique within the group:
///
/// ```compile_fail
/// #[derive(measured::LabelGroup)]
/// struct Labels {
///     a: &'static str,
///     #[label(rename = "a")]
///     b: &'static str,
/// }
/// ```
///
/// Histograms add an `le` label, summaries add a `quantile` label, and state sets add a label named after the metric,
/// so don't use those names in label groups for those metrics.
///
/// # Outputs
///
/// * `impl LabelGroup for T { ... }`
/// * `struct TSet { ... }`
/// * `impl LabelGroupSet for TSet { ... }`
/// * `impl TSet { pub fn new(...) -> Self {} }`
///     - `new` contains args for all the non-default fields, in the order they are declared.
/// * `impl Default for TSet { ... }`
///     - only implemented if all fields are default fields.
///
/// # Example
///
/// Enable the `lasso` feature for this example.
///
/// ```
/// # #[cfg(feature = "lasso")]
/// # {
/// use measured::lasso::{RodeoReader, ThreadedRodeo};
///
/// #[derive(measured::LabelGroup)]
/// #[label(set = ResponseSet)]
/// struct Response<'a> {
///     kind: StatusCode,
///
///     /// route paths are known up front, and stored in a `RodeoReader`
///     #[label(fixed_with = RodeoReader)]
///     route: &'a str,
///
///     /// user names are not known up-front and are allocated on-demand in a ThreadedRodeo
///     #[label(dynamic_with = ThreadedRodeo, default)]
///     user_name: &'a str,
/// }
///
/// #[derive(measured::FixedCardinalityLabel, Copy, Clone)]
/// enum StatusCode {
///     Ok = 200,
///     BadRequest = 400,
///     InternalServerError = 500,
/// }
///
/// let set = ResponseSet::new(
///     ["/foo/bar", "/home"]
///         .into_iter()
///         .collect::<measured::lasso::Rodeo>()
///         .into_reader(),
/// );
///
/// use measured::label::LabelGroupSet as _;
///
/// let response = Response {
///     kind: StatusCode::InternalServerError,
///     route: "/home",
///     user_name: "conradludgate",
/// };
/// assert_eq!(set.encode(response), Some((5, 0)));
///
/// let response = Response {
///     kind: StatusCode::Ok,
///     route: "/foo/bar",
///     user_name: "conradludgate",
/// };
/// assert_eq!(set.encode(response), Some((0, 0)));
///
/// // the dynamic value `"conradludgate"` was inserted into the set
/// assert_eq!(set.user_name.len(), 1);
/// # }
/// ```
pub use measured_derive::LabelGroup;
/// Implement [`MetricGroup`] on a `struct`
///
/// A [`MetricGroup`] is a collection of named [`Metric`]s, [`MetricVec`]s, or nested [`MetricGroup`]s.
///
/// # Container attributes
///
/// * `new(..args)` - The arguments the generated `fn new() -> Self` should take. If not provided, no new function is generated.
///
/// # Field attributes
///
/// Field initialization with `init`, `metadata`, or `label_set` requires
/// `#[metric(new(...))]` on the struct. Without it, construct the fields yourself.
///
/// ## Nested groups
/// These are for fields that also implement [`MetricGroup`]
///
/// * `namespace = "..."` - The field represents a nested group with the given namespace.
/// * `flatten` - The field represents a nested group with no namespacing.
/// * `init = expr` - The expression needed to initialise the nested metric group.
///
/// ## Metrics
/// These are for fields that implement [`MetricFamilyEncoding`](metric::MetricFamilyEncoding)
///
/// * `rename = "..."` - By default, metrics take on the field name in snake case. rename allows renaming them.
/// * `unit = "..."` - Optional family unit, such as `"seconds"` or `"bytes"`. The metric name
///   (after any rename) must end in `_<unit>`, optionally followed by `_total`. This attribute
///   cannot be used on nested groups. OpenMetrics and protobuf preserve units; classic text omits them.
/// * `metadata = expr` - The metadata to initialise a [`Metric`] or [`MetricVec`] with.
/// * `label_set = expr` - The [`LabelGroupSet`](label::LabelGroupSet) to initialise a [`MetricVec`] with.
/// * `init = expr` - The expression needed to initialise the metric, if it cannot be defaulted.
///
/// `_total` is accepted only for counter families. Info and state set metrics cannot have units.
/// Type aliases and generic fields are checked using [`MetricFamilyEncoding::KIND`](metric::MetricFamilyEncoding::KIND).
/// Custom families using counter unit suffixes must supply that associated constant.
///
/// ```compile_fail,E0080
/// use measured::{Gauge, MetricGroup};
/// #[derive(Default, MetricGroup)]
/// struct Metrics {
///     #[metric(unit = "seconds")]
///     wait_seconds_total: Gauge,
/// }
/// let mut encoder = measured_prometheus_text::BufferedOpenMetricsEncoder::new();
/// Metrics::default().collect_group_into(&mut encoder).unwrap();
/// ```
///
/// ```compile_fail,E0080
/// use measured::{InfoMetric, MetricGroup};
/// #[derive(Default, MetricGroup)]
/// struct Metrics {
///     #[metric(unit = "seconds")]
///     build_seconds: InfoMetric<measured::label::NoLabels>,
/// }
/// let mut encoder = measured_prometheus_text::BufferedOpenMetricsEncoder::new();
/// Metrics::default().collect_group_into(&mut encoder).unwrap();
/// ```
///
/// Literal field doc comments become the metric family's help text, with surrounding whitespace
/// trimmed. Non-literal doc attributes, such as `#[doc = include_str!(...)]`, are ignored.
/// Family help and units are distinct from `metadata`, which configures the metric's state,
/// such as histogram bucket boundaries.
///
/// # Outputs
///
/// * `impl MetricGroup for T { ... }`
/// * `impl MetricGroup { pub fn new(...) -> Self { ... } }`
///
/// # Example
///
/// ```
/// use measured::metric::histogram::Thresholds;
/// use measured::{Histogram, MetricGroup};
///
/// #[derive(MetricGroup)]
/// #[metric(new())]
/// struct Metrics {
///     /// Time spent handling requests.
///     #[metric(unit = "seconds", metadata = Thresholds::with_buckets([0.01, 0.1, 1.0]))]
///     request_duration_seconds: Histogram<3>,
/// }
///
/// let metrics = Metrics::new();
/// metrics.request_duration_seconds.observe(0.05);
/// assert_eq!(metrics.request_duration_seconds.sample().count(), 1);
/// ```
pub use measured_derive::MetricGroup;
pub use metric::group::MetricGroup;
#[cfg(feature = "thread-local")]
pub use metric::thread_local::{
    ThreadLocalCounter, ThreadLocalCounterVec, ThreadLocalHistogram, ThreadLocalHistogramVec,
};

/// A [`Metric`] that counts individual observations from an event or sample stream in configurable buckets.
/// Similar to a Summary, it also provides a sum of observations and an observation count.
///
/// ```
/// use measured::Histogram;
/// use measured::metric::MetricFamilyEncoding;
/// use measured::metric::histogram::Thresholds;
/// use measured::metric::name::MetricName;
/// use measured_prometheus_text::BufferedTextEncoder;
///
/// // create a histogram with 8 buckets starting at 0.01, increasing by 2x each time up to 2.56
/// let histogram = Histogram::with_metadata(Thresholds::<8>::exponential_buckets(0.01, 2.0));
/// // observe a value
/// histogram.get_metric().observe(1.0);
///
/// // sample the histogram and encode the value to a textual format.
/// let mut text_encoder = BufferedTextEncoder::new();
/// let name = MetricName::from_str("my_first_histogram");
/// histogram
///     .collect_family_into(
///         name,
///         measured::metric::group::FamilyMeta::new(),
///         &mut text_encoder,
///     )
///     .unwrap();
/// let bytes = text_encoder.finish();
/// ```
pub type Histogram<const N: usize> = Metric<HistogramState<N>>;

/// A collection of multiple [`Histogram`]s, keyed by [`LabelGroup`]s
///
/// ```
/// use measured::label::StaticLabelSet;
/// use measured::metric::MetricFamilyEncoding;
/// use measured::metric::histogram::Thresholds;
/// use measured::metric::name::MetricName;
/// use measured::{FixedCardinalityLabel, HistogramVec, LabelGroup};
/// use measured_prometheus_text::BufferedTextEncoder;
///
/// // Define a fixed cardinality label
///
/// #[derive(FixedCardinalityLabel, Copy, Clone)]
/// enum Operation {
///     Create,
///     Update,
///     Delete,
/// }
///
/// // Define a label group, consisting of 1 or more label values
///
/// #[derive(LabelGroup)]
/// #[label(set = MyLabelGroupSet)]
/// struct MyLabelGroup {
///     operation: Operation,
/// }
///
/// // create a histogram vec
/// let histograms = HistogramVec::with_label_set_and_metadata(
///     MyLabelGroupSet::new(),
///     Thresholds::<8>::exponential_buckets(0.01, 2.0),
/// );
/// // observe a value
/// histograms.observe(MyLabelGroup { operation: Operation::Create }, 0.5);
/// histograms.observe(MyLabelGroup { operation: Operation::Delete }, 2.0);
///
/// // sample the histograms and encode the values to a textual format.
/// let mut text_encoder = BufferedTextEncoder::new();
/// let name = MetricName::from_str("my_first_histogram");
/// histograms
///     .collect_family_into(
///         name,
///         measured::metric::group::FamilyMeta::new(),
///         &mut text_encoder,
///     )
///     .unwrap();
/// let bytes = text_encoder.finish();
/// ```
pub type HistogramVec<L, const N: usize> = MetricVec<HistogramState<N>, L>;

/// A [`Metric`] that represents a single numerical value that only ever goes up.
///
/// ```
/// use measured::Counter;
/// use measured::metric::MetricFamilyEncoding;
/// use measured::metric::name::MetricName;
/// use measured_prometheus_text::BufferedTextEncoder;
///
/// // create a counter
/// let counter = Counter::new();
/// // increment the counter value
/// counter.inc();
///
/// // sample the counter and encode the value to a textual format.
/// let mut text_encoder = BufferedTextEncoder::new();
/// let name = MetricName::from_str("my_first_counter");
/// counter
///     .collect_family_into(
///         name,
///         measured::metric::group::FamilyMeta::new(),
///         &mut text_encoder,
///     )
///     .unwrap();
/// let bytes = text_encoder.finish();
/// ```
pub type Counter = Metric<CounterState>;

/// A collection of multiple [`Counter`]s, keyed by [`LabelGroup`]s
///
/// ```
/// use measured::label::StaticLabelSet;
/// use measured::metric::MetricFamilyEncoding;
/// use measured::metric::name::MetricName;
/// use measured::{CounterVec, FixedCardinalityLabel, LabelGroup};
/// use measured_prometheus_text::BufferedTextEncoder;
///
/// // Define a fixed cardinality label
///
/// #[derive(FixedCardinalityLabel, Copy, Clone)]
/// enum Operation {
///     Create,
///     Update,
///     Delete,
/// }
///
/// // Define a label group, consisting of 1 or more label values
///
/// #[derive(LabelGroup)]
/// #[label(set = MyLabelGroupSet)]
/// struct MyLabelGroup {
///     operation: Operation,
/// }
///
/// // create a counter vec
/// let counters = CounterVec::with_label_set(MyLabelGroupSet::new());
/// // increment the counter at a given label
/// counters.inc(MyLabelGroup { operation: Operation::Create });
/// counters.inc(MyLabelGroup { operation: Operation::Delete });
///
/// // sample the counters and encode the values to a textual format.
/// let mut text_encoder = BufferedTextEncoder::new();
/// let name = MetricName::from_str("my_first_counter");
/// counters
///     .collect_family_into(
///         name,
///         measured::metric::group::FamilyMeta::new(),
///         &mut text_encoder,
///     )
///     .unwrap();
/// let bytes = text_encoder.finish();
/// ```
pub type CounterVec<L> = MetricVec<CounterState, L>;

/// A [`Metric`] that represents a single numerical value that can go up or down over time.
///
/// ```
/// use measured::Gauge;
/// use measured::metric::MetricFamilyEncoding;
/// use measured::metric::name::MetricName;
/// use measured_prometheus_text::BufferedTextEncoder;
///
/// // create a gauge
/// let gauge = Gauge::new();
/// // increment the gauge value
/// gauge.get_metric().inc();
///
/// // sample the gauge and encode the value to a textual format.
/// let mut text_encoder = BufferedTextEncoder::new();
/// let name = MetricName::from_str("my_first_gauge");
/// gauge
///     .collect_family_into(
///         name,
///         measured::metric::group::FamilyMeta::new(),
///         &mut text_encoder,
///     )
///     .unwrap();
/// let bytes = text_encoder.finish();
/// ```
pub type Gauge = Metric<GaugeState>;

/// A collection of multiple [`Gauge`]s, keyed by [`LabelGroup`]s
///
/// ```
/// use measured::label::StaticLabelSet;
/// use measured::metric::MetricFamilyEncoding;
/// use measured::metric::name::MetricName;
/// use measured::{FixedCardinalityLabel, GaugeVec, LabelGroup};
/// use measured_prometheus_text::BufferedTextEncoder;
///
/// // Define a fixed cardinality label
///
/// #[derive(FixedCardinalityLabel, Copy, Clone)]
/// enum Operation {
///     Create,
///     Update,
///     Delete,
/// }
///
/// // Define a label group, consisting of 1 or more label values
///
/// #[derive(LabelGroup)]
/// #[label(set = MyLabelGroupSet)]
/// struct MyLabelGroup {
///     operation: Operation,
/// }
///
/// // create a gauge vec
/// let gauges = GaugeVec::with_label_set(MyLabelGroupSet::new());
/// // increment the gauge at a given label
/// gauges.inc(MyLabelGroup { operation: Operation::Create });
/// gauges.inc(MyLabelGroup { operation: Operation::Delete });
///
/// // sample the gauges and encode the values to a textual format.
/// let mut text_encoder = BufferedTextEncoder::new();
/// let name = MetricName::from_str("my_first_gauge");
/// gauges
///     .collect_family_into(
///         name,
///         measured::metric::group::FamilyMeta::new(),
///         &mut text_encoder,
///     )
///     .unwrap();
/// let bytes = text_encoder.finish();
/// ```
pub type GaugeVec<L> = MetricVec<GaugeState, L>;

/// A [`Metric`] that represents a single numerical value that can go up or down over time.
///
/// ```
/// use measured::FloatGauge;
/// use measured::metric::MetricFamilyEncoding;
/// use measured::metric::name::MetricName;
/// use measured_prometheus_text::BufferedTextEncoder;
///
/// // create a gauge
/// let gauge = FloatGauge::new();
/// // increment the gauge value
/// gauge.get_metric().inc();
///
/// // sample the gauge and encode the value to a textual format.
/// let mut text_encoder = BufferedTextEncoder::new();
/// let name = MetricName::from_str("my_first_gauge");
/// gauge
///     .collect_family_into(
///         name,
///         measured::metric::group::FamilyMeta::new(),
///         &mut text_encoder,
///     )
///     .unwrap();
/// let bytes = text_encoder.finish();
/// ```
pub type FloatGauge = Metric<FloatGaugeState>;

/// A collection of multiple [`FloatGauge`]s, keyed by [`LabelGroup`]s
///
/// ```
/// use measured::label::StaticLabelSet;
/// use measured::metric::MetricFamilyEncoding;
/// use measured::metric::name::MetricName;
/// use measured::{FixedCardinalityLabel, FloatGaugeVec, LabelGroup};
/// use measured_prometheus_text::BufferedTextEncoder;
///
/// // Define a fixed cardinality label
///
/// #[derive(FixedCardinalityLabel, Copy, Clone)]
/// enum Operation {
///     Create,
///     Update,
///     Delete,
/// }
///
/// // Define a label group, consisting of 1 or more label values
///
/// #[derive(LabelGroup)]
/// #[label(set = MyLabelGroupSet)]
/// struct MyLabelGroup {
///     operation: Operation,
/// }
///
/// // create a gauge vec
/// let gauges = FloatGaugeVec::with_label_set(MyLabelGroupSet::new());
/// // increment the gauge at a given label
/// gauges.inc(MyLabelGroup { operation: Operation::Create });
/// gauges.inc(MyLabelGroup { operation: Operation::Delete });
///
/// // sample the gauges and encode the values to a textual format.
/// let mut text_encoder = BufferedTextEncoder::new();
/// let name = MetricName::from_str("my_first_gauge");
/// gauges
///     .collect_family_into(
///         name,
///         measured::metric::group::FamilyMeta::new(),
///         &mut text_encoder,
///     )
///     .unwrap();
/// let bytes = text_encoder.finish();
/// ```
pub type FloatGaugeVec<L> = MetricVec<FloatGaugeState, L>;

pub use metric::callback::{CallbackCounter, CallbackFloatCounter, CallbackFloatGauge, CallbackGauge, CallbackMetric};
pub use metric::info::InfoMetric;

/// A float [`Counter`], for counters of non-integer values like seconds.
pub type FloatCounter = Metric<metric::counter::FloatCounterState>;

/// A collection of multiple [`FloatCounter`]s, keyed by [`LabelGroup`]s.
pub type FloatCounterVec<L> = MetricVec<metric::counter::FloatCounterState, L>;

/// A [`GaugeHistogram`](metric::histogram::GaugeHistogramState), for distributions of values that can be removed.
pub type GaugeHistogram<const N: usize> = Metric<metric::histogram::GaugeHistogramState<N>>;

/// A collection of multiple [`GaugeHistogram`]s, keyed by [`LabelGroup`]s.
pub type GaugeHistogramVec<L, const N: usize> = MetricVec<metric::histogram::GaugeHistogramState<N>, L>;

pub use metric::exemplar::Exemplar;
pub use metric::state_set::StateSet;

/// A [`Counter`] that records when each series was created. See [`Created`](metric::created::Created)
pub type CreatedCounter = Metric<metric::created::Created<metric::counter::CounterState>>;
/// A [`CounterVec`] that records when each series was created. See [`Created`](metric::created::Created)
pub type CreatedCounterVec<L> = MetricVec<metric::created::Created<metric::counter::CounterState>, L>;
/// A [`FloatCounter`] that records when each series was created. See [`Created`](metric::created::Created)
pub type CreatedFloatCounter = Metric<metric::created::Created<metric::counter::FloatCounterState>>;
/// A [`FloatCounterVec`] that records when each series was created. See [`Created`](metric::created::Created)
pub type CreatedFloatCounterVec<L> = MetricVec<metric::created::Created<metric::counter::FloatCounterState>, L>;
/// A [`Histogram`] that records when each series was created. See [`Created`](metric::created::Created)
pub type CreatedHistogram<const N: usize> = Metric<metric::created::Created<metric::histogram::HistogramState<N>>>;
/// A [`HistogramVec`] that records when each series was created. See [`Created`](metric::created::Created)
pub type CreatedHistogramVec<L, const N: usize> =
    MetricVec<metric::created::Created<metric::histogram::HistogramState<N>>, L>;

/// A [`Counter`] that records the most recent [`Exemplar`].
pub type ExemplarCounter = Metric<metric::exemplar::ExemplarCounterState>;
/// A [`CounterVec`] that records the most recent [`Exemplar`] of each series.
pub type ExemplarCounterVec<L> = MetricVec<metric::exemplar::ExemplarCounterState, L>;
/// A [`Histogram`] that records the most recent [`Exemplar`] in each bucket.
pub type ExemplarHistogram<const N: usize> = Metric<metric::exemplar::ExemplarHistogramState<N>>;
/// A [`HistogramVec`] that records the most recent [`Exemplar`] in each bucket of each series.
pub type ExemplarHistogramVec<L, const N: usize> = MetricVec<metric::exemplar::ExemplarHistogramState<N>, L>;

# Sensor gap feature projection and training-only scaling

This specification adds deterministic, bounded feature projection and scaling
to `sensor-gap-baseline`. It does not change `compare_baselines` or its
validation and prediction path.

## Public records and operations

`ProjectedGap(split, rows)` is immutable. `split` is one of `train`,
`validation`, or `test`. `rows` is an immutable tuple aligned with one gap and
has exactly 3, 12, or 36 entries. Each entry is either `None` (the projected
row abstains because pre-gap T4 context is absent) or an immutable eight-float
tuple in the order below. Public records reject mutable collections, booleans,
non-finite values, and values outside the field bounds in this specification.

`ScaledGap(split, rows)` is a separate immutable record with the same split,
alignment and row-count rules as `ProjectedGap`. Its rows have eight finite
normalized values or `None`. Normalized values may be negative or outside the
raw sensor-derived ranges; `ScaledGap` is never accepted where a raw
`ProjectedGap` is required.

`project_gap(example, *, series_id, gap_start_step, assignment, anchor=None)`
uses the existing baseline `_validate_call` boundary. It validates the full
parent record, explicit split assignment, purge, full gap interval, and optional
anchor before projection. Parent labels may be checked for consistency at this
public boundary, but the row-computation helper receives only validated
observed `ModelFeatures`, pre-gap context and the optional validated observed
anchor. It has no labels argument.

`FeatureScaler(means, scales)` is immutable and has exactly eight finite means
and eight finite scales at least the smallest positive normal binary64 value.
Means have no raw-feature range restriction; fitted means come from bounded
training values, while an explicitly constructed scaler may use any finite
center. `fit_scaler(projected_gaps)` accepts an immutable tuple of
`ProjectedGap` records, rejects an empty tuple and any record not marked
`train`, and refuses more than 10,000 projected row slots in total before
flattening or collecting values. `None` slots count toward this bound. It fits
each column independently from its non-`None` values using the
population mean and population standard deviation. A constant column uses
scale `1.0`. Every usable raw row has eight finite values; partial-column rows
are malformed. At least one non-`None` row is required across the collection,
so an all-abstention training collection is rejected and no column receives an
imaginary default.

`transform(projected_gap, scaler)` applies that fixed scaler to one validated
raw projected gap and returns `ScaledGap`. It preserves the split, row order,
and `None` entries; it never refits or mutates the scaler. Each value is
`(raw - mean) / scale`. Any non-finite intermediate or output is rejected.
The split marker is a caller-provided contract
field: these records cannot prove dataset provenance or detect a dishonest
caller who relabels held-out material as training data.

## Projection

The eight ordered fields are:

1. preceding observed T4, in degrees Celsius;
2. elapsed ten-minute steps since that T4 observation;
3. median temperature change across available allowed rooms;
4. median relative-humidity change across available allowed rooms;
5. T5 change;
6. T3 change;
7. RH_5 change;
8. unscaled median absolute deviation of the available temperature changes.

The only current/anchor neighbor channels are T1, T2, T3, T5, T7, T8, T9,
RH_1, RH_2, RH_3, RH_5, RH_7, RH_8, and RH_9. T4/RH_4 are target channels;
T6/RH_6 are excluded outdoor channels. A channel change is current observed
value minus anchor observed value and exists only when both values for that
channel are present. Temperature and humidity medians use their respective
available changes. MAD is the median of absolute deviations from the median
temperature change. Empty medians and MAD become `0.0` only after their
available inputs have been collected. Missing individual T5, T3, or RH_5
changes become `0.0` in their respective fields.

Without pre-gap T4 context, every output row is `None`; an anchor is invalid.
With context and no anchor row, each output row contains preceding T4 and
elapsed steps followed by six zeros. With an anchor, each gap step uses only
that step's observed allowed neighbors and the validated pre-gap anchor.
Elapsed steps are from 1 through 71. No future row, hidden label, masked
current T4/RH_4 value, or T6/RH_6 value enters projection. Gap duration does
not enter a feature.

## Bounds and errors

`ProjectedGap` has exactly 3, 12, or 36 rows. Projection inherits the baseline
bounds:
gap length is 3/12/36, the assignment purge is 36 steps, IDs are bounded ASCII,
sensor values are finite and in their declared units, and the optional anchor
must match the series, derived anchor index and preceding T4. The projected
field bounds are T4 `[-50, 60]`, elapsed `[1, 71]`, median/delta temperature
`[-110, 110]`, median/delta humidity `[-100, 100]`, and temperature MAD
`[0, 220]`.

`ScaledGap` rejects malformed rows and non-finite normalized values, but does
not apply the raw physical ranges to normalized fields. Scaler fitting and
transform reject malformed or forged public records, non-finite/boolean
inputs, nonpositive or unrepresentable scales, raw out-of-range values, and
any mean/variance or normalization arithmetic that becomes non-finite.
Oversized tuples are
rejected before flattening or deriving intermediate collections. No arbitrary
iterables, I/O, network, clock, or global mutable state are accepted or used.

## Independent acceptance oracles

With anchor T4 `20`, elapsed `3`, temperature changes
`(-2, 0, 2, 6, None, None, None)` for `(T1,T2,T3,T5,T7,T8,T9)` and humidity
changes `(1, 3, None, -1, None, None, None)` for the corresponding allowed RH
rooms, projection is `(20, 3, 1, 1, 6, 2, -1, 2)`. The value at `s-1` is not
an admissible anchor for a gap beginning at `s` when it disagrees with the
pre-gap context. Wrong-series, cross-split, and full-interval boundary cases
are rejected through the existing validator.

For common valid rows, 3/12/36-step projections share an identical prefix.
Changing labels, masked current T4/RH_4, excluded T6/RH_6, or future rows does
not change projected features. With training elapsed values 3, 4, and 5, the
elapsed mean is 4 and population scale is `sqrt(2/3)`; a constant column has
scale 1. Held-out extremes cannot change the fitted state, and mixed-split
fitting fails.

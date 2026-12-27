# Single-capture storage experiment

Prototype an inline two-offset variant inside the existing reference-counted
capture storage. One-group captures need one allocation instead of two on first
Save and copy on write; larger groups retain separate boxed offsets. Preserve
lazy Save behavior, all charge weights, conservative workspace constants and
public capture output. Add an inline-boundary clone-isolation check and a
compile-time header-size bound. This experiment awaits paired timing and full
qualification before release; it is not a published throughput claim.

The first version passed full qualification but the broader ABBA comparison
was mixed and is held. A follow-up prototype outlines Save allocation/copy
machinery into one helper; charges, tracing, lazy initialization and operations
are unchanged. This placement variant still needs accounting and timing.

The placement variant passed ten VM tests, read-only review and all 14,378
accounting comparisons. A 49-case ABBA comparison still shows mixed results
and regressions, so both variants remain held without Ready records or PRs.
Preserve raw timings, source/binary hashes, unchanged cgroup throttle counters,
and the static cache/slot-table comparison with PikeVM. The earlier full BUILD
qualifies only the first source; no full-qualification claim is made for the
held placement variant.

# Single-capture storage experiment

Prototype an inline two-offset variant inside the existing reference-counted
capture storage. One-group captures need one allocation instead of two on first
Save and copy on write; larger groups retain separate boxed offsets. Preserve
lazy Save behavior, all charge weights, conservative workspace constants and
public capture output. Add an inline-boundary clone-isolation check and a
compile-time header-size bound. This experiment awaits paired timing and full
qualification before release; it is not a published throughput claim.

## ADD VALIDATION SNAPSHOT PROJECTION FOR SENSOR-GAP ARTIFACT

Add a bounded in-memory projection from fixed typed candidate attempts,
validation-only score records, and frozen arm scalers into the pure artifact
export state. Reuse the existing pooled validation lock semantics and require
an explicit owned development example and metadata. The projection does not
run training or scoring and does not attest that typed values share one run.

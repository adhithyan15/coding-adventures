(** Self-corpus evaluator for [code/specs/fixtures/test-bootstrap-v1/cases.tfv]
    (TF01 section 4).

    Purely evaluates parsed TFV records against {!Harness.ctx} and reports
    malformed records as [corpus-malformed] and disagreements as
    [corpus-mismatch]. Performs no filesystem or environment I/O. *)

val check_record : Harness.ctx -> Tfv.record -> Verdict.t
val build_suite : Tfv.record list -> Harness.suite

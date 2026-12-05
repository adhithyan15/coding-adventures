(** Level 0 verdict core and closed 15-ID failure vocabulary (TF01 sections 3,
    5.3, and 8.2).

    Pure functions: they never throw, print, or read configuration. *)

val l0_failure_ids : string list
val pbt_failure_ids : string list
val fuzz_failure_ids : string list
val registered_failure_ids : string list

val is_registered_failure_id : string -> bool
(** [true] iff [id] belongs to the closed 15-ID TF01 failure vocabulary. *)

type t = Pass | Fail of { failure_id : string; message : string }

val deep_equal : Tfv.value -> Tfv.value -> t
(** Pure bit-exact structural comparison over {!Tfv.value}. *)

val error_is : string option -> string -> t
(** Pure error-ID match: [None] yields [no-error]; a mismatch yields
    [wrong-error]. *)

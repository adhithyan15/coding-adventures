(* Pure Level 0 verdict core and closed 15-ID failure vocabulary
   (TF01 §3, §5.3, §8.2). *)

let l0_failure_ids =
  [
    "not-deep-equal";
    "no-error";
    "wrong-error";
    "panic";
    "corpus-mismatch";
    "corpus-malformed";
  ]

(* Re-use the L2 property failure vocabulary defined in Types so the list
   never drifts between L0 and L2. *)
let pbt_failure_ids = Types.failure_ids

let fuzz_failure_ids =
  [ "fuzz-crash"; "fuzz-timeout"; "fuzz-oom"; "fuzz-leak"; "fuzz-panic" ]

let registered_failure_ids =
  l0_failure_ids @ pbt_failure_ids @ fuzz_failure_ids

let is_registered_failure_id id = List.mem id registered_failure_ids

type t = Pass | Fail of { failure_id : string; message : string }

let deep_equal actual expected =
  if Tfv.values_equal actual expected then Pass
  else
    Fail
      {
        failure_id = "not-deep-equal";
        message =
          Printf.sprintf "expected %s, got %s"
            (Tfv.encode_value expected)
            (Tfv.encode_value actual);
      }

let error_is raised expected_id =
  match raised with
  | None ->
      Fail
        {
          failure_id = "no-error";
          message =
            Printf.sprintf "expected error \"%s\", none raised" expected_id;
        }
  | Some id when String.equal id expected_id -> Pass
  | Some id ->
      Fail
        {
          failure_id = "wrong-error";
          message =
            Printf.sprintf "expected error \"%s\", got \"%s\"" expected_id id;
        }

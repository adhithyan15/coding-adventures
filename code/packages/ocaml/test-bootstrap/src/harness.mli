(** Level 0 test runner, CLI parser, panic containment, and TAP v14 reporter
    (TF01 sections 5, 6, and 8.3). *)

val lane : string
val usage_exit : int

exception Usage_error of string

type options = { seed : int64; sabotage : bool }

val default_options : options
val parse_args : string list -> options

type ctx = { seed : int64; sabotage : bool }

val ctx_deep_equal : ctx -> Tfv.value -> Tfv.value -> Verdict.t
val ctx_error_is : ctx -> string option -> string -> Verdict.t

type outcome = { id : string; verdict : Verdict.t }

type summary = {
  total : int;
  passed : int;
  failed : int;
  bailed : bool;
  outcomes : outcome list;
}

val exit_code : summary -> int
val yaml_quote : string -> string

type suite

val create_suite : unit -> suite
val add : suite -> string -> (ctx -> Verdict.t) -> unit

val run :
  ?options:options ->
  write_out:(string -> unit) ->
  flush_out:(unit -> unit) ->
  ?write_err:(string -> unit) ->
  suite ->
  summary

val run_main_with :
  write_out:(string -> unit) ->
  flush_out:(unit -> unit) ->
  write_err:(string -> unit) ->
  suite ->
  string list ->
  int

val run_main : suite -> string list -> int

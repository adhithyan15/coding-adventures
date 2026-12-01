(** Level 1 Jest/Vitest-style assertion matchers built on TF01 deep equality
    and explicit negation ({!not_}). *)

exception Assertion_error of { message : string; operator : string }

type 'a expectation

val expect : 'a -> 'a expectation
val not_ : 'a expectation -> 'a expectation

val to_be :
  ?eq:('a -> 'a -> bool) ->
  ?show:('a -> string) ->
  'a ->
  'a expectation ->
  unit

val to_be_phys : ?show:('a -> string) -> 'a -> 'a expectation -> unit
val to_be_f64 : float -> float expectation -> unit
val to_equal : ('a -> Tfv.value) -> 'a -> 'a expectation -> unit
val to_equal_tfv : Tfv.value -> Tfv.value expectation -> unit

val to_strict_equal :
  ?extra_check:('a -> 'a -> bool) ->
  ('a -> Tfv.value) ->
  'a ->
  'a expectation ->
  unit

val to_be_true : bool expectation -> unit
val to_be_false : bool expectation -> unit
val to_be_truthy : bool expectation -> unit
val to_be_falsy : bool expectation -> unit
val to_be_null : 'a option expectation -> unit
val to_be_none : 'a option expectation -> unit
val to_be_some : 'a option expectation -> unit
val to_be_ok : ('a, 'e) result expectation -> unit
val to_be_error : ('a, 'e) result expectation -> unit
val to_be_nan : float expectation -> unit
val to_be_close_to : ?precision:int -> float -> float expectation -> unit

val to_be_greater_than :
  ?cmp:('a -> 'a -> int) -> ?show:('a -> string) -> 'a -> 'a expectation -> unit

val to_be_greater_than_or_equal :
  ?cmp:('a -> 'a -> int) -> ?show:('a -> string) -> 'a -> 'a expectation -> unit

val to_be_less_than :
  ?cmp:('a -> 'a -> int) -> ?show:('a -> string) -> 'a -> 'a expectation -> unit

val to_be_less_than_or_equal :
  ?cmp:('a -> 'a -> int) -> ?show:('a -> string) -> 'a -> 'a expectation -> unit

val to_be_greater_than_f64 : float -> float expectation -> unit
val to_be_greater_than_or_equal_f64 : float -> float expectation -> unit
val to_be_less_than_f64 : float -> float expectation -> unit
val to_be_less_than_or_equal_f64 : float -> float expectation -> unit
val to_contain_substring : string -> string expectation -> unit
val to_contain : ?eq:('a -> 'a -> bool) -> 'a -> 'a list expectation -> unit
val to_contain_tfv : Tfv.value -> Tfv.value list expectation -> unit
val to_have_length : ('a -> int) -> int -> 'a expectation -> unit
val to_have_string_length : int -> string expectation -> unit
val to_have_list_length : int -> 'a list expectation -> unit
val to_throw : ?substring:string -> (unit -> 'a) expectation -> unit
val to_throw_matching : (exn -> bool) -> (unit -> 'a) expectation -> unit

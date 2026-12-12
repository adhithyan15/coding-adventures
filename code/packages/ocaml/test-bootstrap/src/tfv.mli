(** TFV v1 strict parser, typed AST, canonical encoder, and bit-exact deep
    equality (TF01 section 2, section 3.1, section 8.1).

    Preserves the VER05q validator surface ([max_input], [max_tokens],
    [validate], [valid], [is_lower_hex_even], [unhex]) while exposing the full
    Level 0 AST, encoder, IEEE-754 float64 helpers, and [values_equal]. *)

val max_input : int
val max_tokens : int
val max_depth : int
val max_int_digits : int

type value =
  | Null
  | Bool of bool
  | Int of Bigint.t
  | F64 of int64
  | Bytes of string
  | Text of string
  | List of value list
  | Map of (value * value) list

type record = { id : string; fields : (string * value) list }

val is_lower_hex_even : string -> bool
val unhex : string -> string
val hex_of_string : string -> string
val valid_record_id : string -> bool
val valid_field_name : string -> bool
val canonical_f64 : int64 -> int64
val f64_bits_of_float : float -> int64
val float_of_f64_bits : int64 -> float
val f64_equal : int64 -> int64 -> bool
val values_equal : value -> value -> bool
val encode_value : value -> string
val encode_record : record -> string
val encode_file : record list -> string
val parse_file : string -> (record list, string) result
val validate : string -> (unit, string) result
val valid : string -> bool

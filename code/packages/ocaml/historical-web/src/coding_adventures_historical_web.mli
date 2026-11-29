(** Pure in-memory implementations of HWEB00's HTTP/0.9 and HTML Tags 1992
    profiles. HTTP strings are byte strings; HTML strings are validated UTF-8.
*)

type error_kind =
  | Invalid_address
  | Invalid_request
  | Invalid_response
  | Invalid_unicode

type error = { kind : error_kind; offset : int option }
type node_kind = Text | Element

type node = {
  kind : node_kind;
  parent_index : int;
  first_child_index : int;
  next_sibling_index : int;
  tag : string option;
  text : string option;
  first_attribute_index : int;
  attribute_count : int;
}

type attribute = { name : string; value : string option }
type document

val encode_http09_request : string -> (string, error) result
(** Encodes a nonempty printable ASCII address as [GET SP address CRLF]. *)

val parse_http09_request : string -> (string, error) result
(** Parses one request line terminated by LF or CRLF and returns address bytes.
*)

val decode_http09_response : string -> (string, error) result
(** Accepts ASCII response bytes and preserves all line endings. *)

val parse_html_tags1992 : string -> (document, error) result
(** Validates UTF-8, then parses the HWEB00 HTML Tags 1992 subset. *)

val node_at : document -> int -> node option
val attribute_at : document -> int -> attribute option
val node_count : document -> int
val attribute_count : document -> int
val root_count : document -> int
val first_root : document -> int

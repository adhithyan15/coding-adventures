(* TFV v1 strict parser, typed AST, canonical encoder, and bit-exact equality
   (TF01 §2, §3.1, §8.1).

   Grammar:

     tfv 1
     # comment
     <id> R<n> K<field> <value> K<field> <value> ...

   A value is one of N T F (null, true, false), I<int> (canonical decimal, at
   most 1000 digits), D<16 hex> (IEEE-754 bits, lowercase), X<hex> and S<hex>
   (bytes / UTF-8 text as even-length lowercase hex), L<n> v1..vn (list) and
   M<n> k1 v1..kn vn (map, no two keys deep-equal). Tokens are separated by
   exactly one ASCII space.

   A count is NEVER used to pre-allocate memory before tokens are consumed. *)

let max_input = 1_048_576
let max_tokens = 200_000
let max_depth = 64
let max_int_digits = 1000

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

exception Bad of string

let is_digit c = c >= '0' && c <= '9'
let all p s = String.for_all p s

let is_lower_hex_even s =
  String.length s mod 2 = 0
  && all (fun c -> is_digit c || (c >= 'a' && c <= 'f')) s

let unhex s =
  let v c = if is_digit c then Char.code c - 48 else Char.code c - 87 in
  String.init
    (String.length s / 2)
    (fun i -> Char.chr ((v s.[2 * i] lsl 4) lor v s.[(2 * i) + 1]))

let hex_digits = "0123456789abcdef"

let add_hex buf s =
  for i = 0 to String.length s - 1 do
    let code = Char.code s.[i] in
    Buffer.add_char buf hex_digits.[code lsr 4];
    Buffer.add_char buf hex_digits.[code land 0x0f]
  done

let hex_of_string s =
  let buf = Buffer.create (2 * String.length s) in
  add_hex buf s;
  Buffer.contents buf

let valid_record_id t =
  t <> ""
  && all
       (fun c ->
         (c >= 'A' && c <= 'Z')
         || (c >= 'a' && c <= 'z')
         || is_digit c || String.contains "._/-" c)
       t

let valid_field_name t =
  t <> ""
  && t.[0] >= 'a'
  && t.[0] <= 'z'
  && all
       (fun c -> (c >= 'a' && c <= 'z') || is_digit c || c = '_')
       (String.sub t 1 (String.length t - 1))

(* Canonical IEEE-754 float64 bits: every NaN collapses to canonical quiet NaN
   0x7ff8000000000000; -0.0 (0x8000000000000000) and +0.0 stay distinct. *)
let canonical_f64 bits =
  let exp_mask = 0x7ff0_0000_0000_0000L in
  let mant_mask = 0x000f_ffff_ffff_ffffL in
  if
    Int64.logand bits exp_mask = exp_mask
    && Int64.logand bits mant_mask <> 0L
  then 0x7ff8_0000_0000_0000L
  else bits

let f64_bits_of_float x = Int64.bits_of_float x
let float_of_f64_bits bits = Int64.float_of_bits bits
let f64_equal a b = Int64.equal (canonical_f64 a) (canonical_f64 b)

(* Length-prefixed canonical structural key so map duplicate-key checks and
   order-insensitive map equality are exact and free of delimiter collisions. *)
let rec add_canonical_key buf = function
  | Null -> Buffer.add_char buf 'N'
  | Bool true -> Buffer.add_char buf 'T'
  | Bool false -> Buffer.add_char buf 'F'
  | Int z ->
      Buffer.add_char buf 'I';
      Buffer.add_string buf (Bigint.to_string z)
  | F64 bits -> Printf.bprintf buf "D%016Lx" (canonical_f64 bits)
  | Bytes s ->
      Buffer.add_char buf 'X';
      add_hex buf s
  | Text s ->
      Buffer.add_char buf 'S';
      add_hex buf s
  | List xs ->
      let parts = List.map canonical_key xs in
      Printf.bprintf buf "L%d:" (List.length parts);
      List.iter
        (fun p -> Printf.bprintf buf "%d:%s" (String.length p) p)
        parts
  | Map entries ->
      let pairs =
        List.map
          (fun (k, item) -> (canonical_key k, canonical_key item))
          entries
        |> List.sort (fun (k1, v1) (k2, v2) ->
               let c = String.compare k1 k2 in
               if c <> 0 then c else String.compare v1 v2)
      in
      Printf.bprintf buf "M%d:" (List.length pairs);
      List.iter
        (fun (kk, kv) ->
          Printf.bprintf buf "%d:%s%d:%s" (String.length kk) kk
            (String.length kv) kv)
        pairs

and canonical_key v =
  let buf = Buffer.create 32 in
  add_canonical_key buf v;
  Buffer.contents buf

let rec values_equal a b =
  match (a, b) with
  | Null, Null -> true
  | Bool x, Bool y -> x = y
  | Int x, Int y -> Bigint.equal x y
  | F64 x, F64 y -> f64_equal x y
  | Bytes x, Bytes y -> String.equal x y
  | Text x, Text y -> String.equal x y
  | List xs, List ys ->
      List.length xs = List.length ys && List.for_all2 values_equal xs ys
  | Map m1, Map m2 ->
      if List.length m1 <> List.length m2 then false
      else
        let cmp (k1, v1) (k2, v2) =
          let c = String.compare k1 k2 in
          if c <> 0 then c else String.compare v1 v2
        in
        let norm m =
          List.map (fun (k, v) -> (canonical_key k, canonical_key v)) m
          |> List.sort cmp
        in
        List.equal
          (fun (k1, v1) (k2, v2) -> String.equal k1 k2 && String.equal v1 v2)
          (norm m1) (norm m2)
  | _ -> false

(* Canonical encoder: reproduces parsed records byte-for-byte. *)
let add_encoded_value buf v =
  let rec go = function
    | Null -> Buffer.add_char buf 'N'
    | Bool true -> Buffer.add_char buf 'T'
    | Bool false -> Buffer.add_char buf 'F'
    | Int z ->
        Buffer.add_char buf 'I';
        Buffer.add_string buf (Bigint.to_string z)
    | F64 bits -> Printf.bprintf buf "D%016Lx" bits
    | Bytes s ->
        Buffer.add_char buf 'X';
        add_hex buf s
    | Text s ->
        Buffer.add_char buf 'S';
        add_hex buf s
    | List xs ->
        Printf.bprintf buf "L%d" (List.length xs);
        List.iter
          (fun item ->
            Buffer.add_char buf ' ';
            go item)
          xs
    | Map entries ->
        Printf.bprintf buf "M%d" (List.length entries);
        List.iter
          (fun (k, item) ->
            Buffer.add_char buf ' ';
            go k;
            Buffer.add_char buf ' ';
            go item)
          entries
  in
  go v

let encode_value v =
  let buf = Buffer.create 32 in
  add_encoded_value buf v;
  Buffer.contents buf

let encode_record r =
  if not (valid_record_id r.id) then
    raise (Error.Argument_error ("bad record id: " ^ r.id));
  let seen = Hashtbl.create 8 in
  let buf = Buffer.create 64 in
  Printf.bprintf buf "%s R%d" r.id (List.length r.fields);
  List.iter
    (fun (name, v) ->
      if not (valid_field_name name) then
        raise (Error.Argument_error ("bad field name: " ^ name));
      if Hashtbl.mem seen name then
        raise (Error.Argument_error ("duplicate field name: " ^ name));
      Hashtbl.add seen name ();
      Printf.bprintf buf " K%s " name;
      add_encoded_value buf v)
    r.fields;
  Buffer.contents buf

let encode_file records =
  let seen = Hashtbl.create 16 in
  let buf = Buffer.create 256 in
  Buffer.add_string buf "tfv 1\n";
  List.iter
    (fun r ->
      if Hashtbl.mem seen r.id then
        raise (Error.Argument_error ("duplicate record id: " ^ r.id));
      Hashtbl.add seen r.id ();
      Buffer.add_string buf (encode_record r);
      Buffer.add_char buf '\n')
    records;
  Buffer.contents buf

(* A count: canonical digits, at most 9. *)
let canonical_nat t =
  if t = "" then raise (Bad "empty count")
  else if not (all is_digit t) then raise (Bad "non-digit in count")
  else if String.length t > 1 && t.[0] = '0' then
    raise (Bad "leading zero in count")
  else if String.length t > 9 then raise (Bad "count too large")
  else int_of_string t

let parse_int body =
  let neg = body <> "" && body.[0] = '-' in
  let digits =
    if neg then String.sub body 1 (String.length body - 1) else body
  in
  if digits = "" then raise (Bad "empty integer");
  if not (all is_digit digits) then raise (Bad "non-digit in integer");
  if digits.[0] = '0' && (String.length digits > 1 || neg) then
    raise (Bad "non-canonical integer");
  if String.length digits > max_int_digits then raise (Bad "integer too long");
  Bigint.of_string body

let parse_f64_hex body =
  if not (String.length body = 16 && is_lower_hex_even body) then
    raise (Bad "float needs exactly 16 lowercase hex digits");
  let v c = if is_digit c then Char.code c - 48 else Char.code c - 87 in
  let acc = ref 0L in
  for i = 0 to 15 do
    acc := Int64.logor (Int64.shift_left !acc 4) (Int64.of_int (v body.[i]))
  done;
  !acc

(* Reads one value; returns the remaining tokens and typed AST value. *)
let rec parse_value depth = function
  | [] -> raise (Bad "record ends early")
  | tok :: rest -> (
      let body = String.sub tok 1 (String.length tok - 1) in
      match tok.[0] with
      | 'N' ->
          if body <> "" then raise (Bad "unexpected body");
          (rest, Null)
      | 'T' ->
          if body <> "" then raise (Bad "unexpected body");
          (rest, Bool true)
      | 'F' ->
          if body <> "" then raise (Bad "unexpected body");
          (rest, Bool false)
      | 'I' -> (rest, Int (parse_int body))
      | 'D' -> (rest, F64 (parse_f64_hex body))
      | 'X' ->
          if not (is_lower_hex_even body) then
            raise (Bad "bytes need even-length lowercase hex");
          (rest, Bytes (unhex body))
      | 'S' ->
          if not (is_lower_hex_even body) then
            raise (Bad "text needs even-length lowercase hex");
          let decoded = unhex body in
          if not (String.is_valid_utf_8 decoded) then
            raise (Bad "text is not strict UTF-8");
          (rest, Text decoded)
      | 'L' -> parse_container true body depth rest
      | 'M' -> parse_container false body depth rest
      | _ -> raise (Bad "unknown tag"))

and parse_container is_list body depth rest =
  if depth + 1 > max_depth then raise (Bad "nesting too deep");
  let count = canonical_nat body in
  if is_list then
    let rec items k ts acc =
      if k = 0 then (ts, List.rev acc)
      else
        let ts', v = parse_value (depth + 1) ts in
        items (k - 1) ts' (v :: acc)
    in
    let rest', vs = items count rest [] in
    (rest', List vs)
  else
    let key_set = Hashtbl.create 8 in
    let rec pairs k ts acc =
      if k = 0 then (ts, List.rev acc)
      else
        let ts1, kv = parse_value (depth + 1) ts in
        let ts2, vv = parse_value (depth + 1) ts1 in
        let kk = canonical_key kv in
        if Hashtbl.mem key_set kk then raise (Bad "duplicate map key");
        Hashtbl.add key_set kk ();
        pairs (k - 1) ts2 ((kv, vv) :: acc)
    in
    let rest', entries = pairs count rest [] in
    (rest', Map entries)

(* One record line: its parsed record and the number of tokens it used. *)
let parse_record line =
  if String.contains line '\r' then
    raise (Bad "carriage return in a record line");
  let tokens = String.split_on_char ' ' line in
  if List.exists (fun t -> t = "") tokens then
    raise (Bad "leading, trailing or doubled space");
  match tokens with
  | rid :: rn :: rest ->
      if not (valid_record_id rid) then raise (Bad "bad record id");
      if rn.[0] <> 'R' then raise (Bad "expected R<n>");
      let count = canonical_nat (String.sub rn 1 (String.length rn - 1)) in
      let seen = Hashtbl.create 8 in
      let rec fields k ts acc =
        if k = 0 then (ts, List.rev acc)
        else
          match ts with
          | [] -> raise (Bad "record ends early")
          | key :: rest ->
              let name = String.sub key 1 (String.length key - 1) in
              if not (key.[0] = 'K' && valid_field_name name) then
                raise (Bad "bad field key");
              if Hashtbl.mem seen name then raise (Bad "duplicate field");
              Hashtbl.add seen name ();
              let rest', v = parse_value 0 rest in
              fields (k - 1) rest' ((name, v) :: acc)
      in
      let trailing, parsed_fields = fields count rest [] in
      if trailing <> [] then raise (Bad "trailing tokens after the last field");
      ({ id = rid; fields = parsed_fields }, List.length tokens)
  | _ -> raise (Bad "a record needs an id and R<n>")

let parse_file input =
  try
    if String.length input > max_input then raise (Bad "input too large");
    if not (String.is_valid_utf_8 input) then
      raise (Bad "document is not valid UTF-8");
    let ls = String.split_on_char '\n' input in
    let ls = match List.rev ls with "" :: r -> List.rev r | _ -> ls in
    (match ls with
    | h :: _ when h = "tfv 1" -> ()
    | _ -> raise (Bad "the first line must be exactly \"tfv 1\""));
    let seen = Hashtbl.create 16 and toks = ref 0 and records = ref [] in
    List.iteri
      (fun i line ->
        if i > 0 && line <> "" && line.[0] <> '#' then (
          let rec_val, used =
            try parse_record line
            with Bad e -> raise (Bad (Printf.sprintf "line %d: %s" (i + 1) e))
          in
          if Hashtbl.mem seen rec_val.id then
            raise (Bad (Printf.sprintf "line %d: duplicate record id" (i + 1)));
          if !toks + used > max_tokens then raise (Bad "too many tokens");
          Hashtbl.add seen rec_val.id ();
          toks := !toks + used;
          records := rec_val :: !records))
      ls;
    Ok (List.rev !records)
  with Bad e -> Error e

let validate input = Result.map ignore (parse_file input)
let valid s = Result.is_ok (validate s)

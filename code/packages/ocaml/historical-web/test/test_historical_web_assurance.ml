(* Native assurance for HWEB20. The oracle below is deliberately a byte-level
   transcription of the wire grammar, independent of the library parser. *)
open Coding_adventures_historical_web
module J = Coding_adventures_test_bootstrap.Strict_json

let check_int = Alcotest.(check int)
let failf fmt = Printf.ksprintf (fun message -> Alcotest.fail message) fmt
let tc name f = Alcotest.test_case name `Quick f
let char n = String.make 1 (Char.chr n)
let bytes2 a b = char a ^ char b

let hex s =
  let n = String.length s in
  if n mod 2 <> 0 then failf "odd-length fixture hex";
  String.init (n / 2) (fun i ->
      Char.chr (int_of_string ("0x" ^ String.sub s (2 * i) 2)))

let find_fixture () =
  let rec search dir remaining =
    let candidate =
      Filename.concat dir "code/specs/fixtures/historical-web-v1/vectors.json"
    in
    if Sys.file_exists candidate then candidate
    else if remaining = 0 then
      failf "cannot find historical-web-v1/vectors.json from %s" dir
    else
      let parent = Filename.dirname dir in
      if parent = dir then failf "fixture not found"
      else search parent (remaining - 1)
  in
  search (Sys.getcwd ()) 12

let read_fixture () =
  let ic = open_in_bin (find_fixture ()) in
  Fun.protect
    ~finally:(fun () -> close_in_noerr ic)
    (fun () ->
      let data = really_input_string ic (in_channel_length ic) in
      match J.parse data with
      | Ok json -> json
      | Error e -> failf "fixture JSON: %s" e)

let member key = function
  | J.Object fields -> (
      try List.assoc key fields
      with Not_found -> failf "missing fixture key %s" key)
  | _ -> failf "expected fixture object for key %s" key

let string = function J.String s -> s | _ -> failf "expected fixture string"
let list = function J.Array xs -> xs | _ -> failf "expected fixture array"

type tree =
  | Text of string
  | Element of string * (string * string option) list * tree list

let rec expected_tree = function
  | J.String text -> Text text
  | J.Object fields ->
      let tag = string (member "tag" (J.Object fields)) in
      let attrs =
        match member "attributes" (J.Object fields) with
        | J.Object attrs ->
            List.map
              (fun (k, v) ->
                ( k,
                  match v with
                  | J.Null -> None
                  | J.String s -> Some s
                  | _ -> failf "bad fixture attribute" ))
              attrs
            |> List.sort compare
        | _ -> failf "fixture attributes must be an object"
      in
      let children =
        List.map expected_tree (list (member "children" (J.Object fields)))
      in
      Element (tag, attrs, children)
  | _ -> failf "fixture tree item has invalid shape"

let actual_tree document =
  (* Keep the verifier iterative too: a 12k-deep input must not make the test
     itself depend on OCaml call-stack depth. The intermediate index tree is
     finalized bottom-up. *)
  let children = Array.make (node_count document) [] in
  let roots = ref [] in
  let todo = ref [] in
  let chain parent first =
    let acc = ref [] and i = ref first in
    while !i >= 0 do
      let n = Option.get (node_at document !i) in
      if n.parent_index <> parent then failf "bad parent link in actual_tree";
      acc := !i :: !acc;
      i := n.next_sibling_index
    done;
    List.rev !acc
  in
  roots := chain (-1) (first_root document);
  todo := !roots;
  while !todo <> [] do
    let i = List.hd !todo in
    todo := List.tl !todo;
    let n = Option.get (node_at document i) in
    if n.kind = Element then (
      let ch = chain i n.first_child_index in
      children.(i) <- ch;
      todo := ch @ !todo)
  done;
  let result = Array.make (node_count document) (Text "") in
  for i = node_count document - 1 downto 0 do
    let n = Option.get (node_at document i) in
    result.(i) <-
      (match n.kind with
      | Text -> Text (Option.get n.text)
      | Element ->
          let attrs =
            List.init n.attribute_count (fun k ->
                let a =
                  Option.get
                    (attribute_at document (n.first_attribute_index + k))
                in
                (a.name, a.value))
            |> List.sort compare
          in
          Element
            (Option.get n.tag, attrs, List.map (Array.get result) children.(i)))
  done;
  List.map (Array.get result) !roots

let expected_error (kind : error_kind) offset (result : (_, error) result) =
  match result with
  | Error e -> e.kind = kind && e.offset = offset
  | Ok _ -> false

let model_address address =
  if address = "" then Error (Invalid_address, None)
  else
    let rec bad i =
      if i = String.length address then None
      else
        let c = Char.code address.[i] in
        if c < 0x21 || c > 0x7e then Some i else bad (i + 1)
    in
    match bad 0 with
    | Some i -> Error (Invalid_address, Some i)
    | None -> Ok ("GET " ^ address ^ "\r\n")

let model_request wire =
  let prefix = "GET " in
  let rec prefix_check i =
    if i = String.length prefix then None
    else if i >= String.length wire || wire.[i] <> prefix.[i] then
      Some (if i < String.length wire then i else String.length wire)
    else prefix_check (i + 1)
  in
  match prefix_check 0 with
  | Some i -> Error (Invalid_request, Some i)
  | None ->
      let n = String.length wire in
      if n = 0 || wire.[n - 1] <> '\n' then Error (Invalid_request, Some n)
      else
        let finish = if n > 4 && wire.[n - 2] = '\r' then n - 2 else n - 1 in
        if finish = 4 then Error (Invalid_request, Some 4)
        else
          let rec address i =
            if i = finish then Ok (String.sub wire 4 (finish - 4))
            else
              let c = Char.code wire.[i] in
              if c < 0x21 || c > 0x7e then Error (Invalid_request, Some i)
              else address (i + 1)
          in
          address 4

let model_response bytes =
  let rec loop i =
    if i = String.length bytes then Ok bytes
    else if Char.code bytes.[i] > 0x7f then Error (Invalid_response, Some i)
    else loop (i + 1)
  in
  loop 0

let check_encoder address =
  match (model_address address, encode_http09_request address) with
  | Ok expected, Ok actual ->
      if expected <> actual then failf "encoder differs from oracle"
  | Error (kind, offset), actual ->
      if not (expected_error kind offset actual) then
        failf "encoder error differs from oracle"
  | Ok _, Error _ -> failf "encoder rejected oracle-valid address"

let check_request wire =
  match (model_request wire, parse_http09_request wire) with
  | Ok expected, Ok actual ->
      if expected <> actual then failf "request parser differs from oracle"
  | Error (kind, offset), actual ->
      if not (expected_error kind offset actual) then
        failf "request error differs from oracle"
  | Ok _, Error _ -> failf "request parser rejected oracle-valid wire"

let check_response bytes =
  match (model_response bytes, decode_http09_response bytes) with
  | Ok expected, Ok actual ->
      if expected <> actual then failf "response decoder differs from oracle"
  | Error (kind, offset), actual ->
      if not (expected_error kind offset actual) then
        failf "response error differs from oracle"
  | Ok _, Error _ -> failf "response decoder rejected oracle-valid wire"

let test_exhaustive_wire () =
  (* 65,793 payloads (empty, each octet, every pair), with both request
     terminators: exactly 131,586 framed requests. *)
  let payloads = ref [ "" ] in
  for a = 0 to 255 do
    payloads := char a :: !payloads;
    for b = 0 to 255 do
      payloads := bytes2 a b :: !payloads
    done
  done;
  check_int "payload domain" 65_793 (List.length !payloads);
  List.iter
    (fun address ->
      check_encoder address;
      check_request ("GET " ^ address ^ "\n");
      check_request ("GET " ^ address ^ "\r\n"))
    !payloads;
  (* Separate short response domain: same 65,793 strings, all octets. *)
  List.iter check_response !payloads;
  check_int "all encoder octets" 256
    (let n = ref 0 in
     for i = 0 to 255 do
       check_encoder (char i);
       incr n
     done;
     !n)

let utf8_scalar n =
  if n <= 0x7f then char n
  else if n <= 0x7ff then bytes2 (0xc0 lor (n lsr 6)) (0x80 lor (n land 0x3f))
  else if n <= 0xffff then
    char (0xe0 lor (n lsr 12))
    ^ char (0x80 lor ((n lsr 6) land 0x3f))
    ^ char (0x80 lor (n land 0x3f))
  else
    char (0xf0 lor (n lsr 18))
    ^ char (0x80 lor ((n lsr 12) land 0x3f))
    ^ char (0x80 lor ((n lsr 6) land 0x3f))
    ^ char (0x80 lor (n land 0x3f))

let short_utf8_error bytes =
  let n = String.length bytes in
  let octet i = Char.code bytes.[i] in
  if n = 1 then if octet 0 <= 0x7f then None else Some 0
  else if n <> 2 then failf "short UTF-8 oracle received length %d" n
  else
    let first = octet 0 and second = octet 1 in
    if first <= 0x7f then if second <= 0x7f then None else Some 1
    else if first >= 0xc2 && first <= 0xdf && second >= 0x80 && second <= 0xbf
    then None
    else Some 0

let test_short_html_utf8_domain () =
  let tested = ref 0 in
  let verify bytes =
    incr tested;
    match (short_utf8_error bytes, parse_html_tags1992 bytes) with
    | None, Ok _ -> ()
    | Some offset, Error e
      when e.kind = Invalid_unicode && e.offset = Some offset ->
        ()
    | None, Error _ -> failf "UTF-8 oracle-valid byte string was rejected"
    | Some offset, _ ->
        failf "UTF-8 oracle invalid offset differs: expected %d" offset
  in
  for a = 0 to 255 do
    verify (char a);
    for b = 0 to 255 do
      verify (bytes2 a b)
    done
  done;
  check_int "all single and pair byte strings" 65_792 !tested

let test_all_unicode_scalars_and_invalid_offsets () =
  let b = Buffer.create 4_500_000 in
  for n = 0 to 0x10ffff do
    if n < 0xd800 || n > 0xdfff then Buffer.add_string b (utf8_scalar n)
  done;
  let source = Buffer.contents b in
  (match parse_html_tags1992 source with
  | Error e ->
      failf "all-scalar input rejected at %s"
        (match e.offset with None -> "none" | Some n -> string_of_int n)
  | Ok doc ->
      check_int "one text node" 1 (node_count doc);
      let text = match node_at doc 0 with Some n -> n.text | None -> None in
      if text <> Some source then
        failf "parser did not preserve every scalar byte sequence";
      if node_at doc (-1) <> None || node_at doc (node_count doc) <> None then
        failf "node lookup is not total");
  let invalid =
    [
      ("\xff", 0);
      ("\xc0\x80", 0);
      ("\xe0\x80\x80", 0);
      ("\xed\xa0\x80", 0);
      ("\xf0\x80\x80\x80", 0);
      ("\xf4\x90\x80\x80", 0);
      ("x\xe2\x82", 1);
      ("x\xe2A\x80", 1);
      ("xx\xf0\x9f\x92", 2);
      ("\x61\x80", 1);
    ]
  in
  List.iter
    (fun (s, offset) ->
      match parse_html_tags1992 s with
      | Error e when e.kind = Invalid_unicode && e.offset = Some offset -> ()
      | _ -> failf "invalid UTF-8 did not report exact original byte %d" offset)
    invalid

let test_flat_arena_and_ownership () =
  let deep_source =
    String.concat "" (List.init 12_000 (fun _ -> "<a>"))
    ^ "x"
    ^ String.concat "" (List.init 12_000 (fun _ -> "</a>"))
  in
  let wide_source = String.concat "" (List.init 12_000 (fun _ -> "<li>x")) in
  let validate ?(expected_attributes = 0) label source expected_nodes
      expected_roots =
    match parse_html_tags1992 source with
    | Error _ -> failf "%s parse rejected" label
    | Ok d ->
        check_int (label ^ " nodes") expected_nodes (node_count d);
        check_int (label ^ " roots") expected_roots (root_count d);
        check_int (label ^ " attributes") expected_attributes
          (attribute_count d);
        let seen = Array.make (node_count d) false in
        let partitions = Array.make (attribute_count d) false in
        let pending = ref [ (-1, first_root d) ] in
        while !pending <> [] do
          let parent, first = List.hd !pending in
          pending := List.tl !pending;
          let i = ref first in
          while !i >= 0 do
            if !i >= node_count d || seen.(!i) then
              failf "%s invalid/cyclic link" label;
            seen.(!i) <- true;
            let n = Option.get (node_at d !i) in
            if n.parent_index <> parent then failf "%s wrong parent link" label;
            if n.attribute_count > 0 then (
              if
                n.first_attribute_index < 0
                || n.first_attribute_index + n.attribute_count
                   > attribute_count d
              then failf "%s invalid attribute partition" label;
              for
                a = n.first_attribute_index
                to n.first_attribute_index + n.attribute_count - 1
              do
                if partitions.(a) then
                  failf "%s overlapping attribute partitions" label;
                partitions.(a) <- true
              done)
            else if n.first_attribute_index <> -1 then
              failf "%s empty attribute partition not -1" label;
            if n.kind = Element then
              pending := (!i, n.first_child_index) :: !pending;
            i := n.next_sibling_index
          done
        done;
        if Array.exists not seen then
          failf "%s has unreachable arena entries" label;
        if Array.exists not partitions then
          failf "%s has orphan attributes" label;
        if
          attribute_at d (-1) <> None
          || attribute_at d (attribute_count d) <> None
        then failf "%s lookup not total" label
  in
  validate "deep" deep_source 12_001 1;
  validate "wide children" ("<ul>" ^ wide_source ^ "</ul>") 24_001 1;
  validate "wide roots" wide_source 24_000 12_000;
  let attributed =
    String.concat "" (List.init 12_000 (fun _ -> "<a href='x'>x</a>"))
  in
  validate ~expected_attributes:12_000 "wide attribute partitions" attributed
    24_000 12_000;
  match parse_html_tags1992 "<a href='original'>text</a>" with
  | Error _ -> failf "ownership input rejected"
  | Ok d ->
      if (match node_at d 0 with Some n -> n.tag | None -> None) <> Some "a"
      then failf "tag snapshot missing";
      if
        (match attribute_at d 0 with Some a -> a.value | None -> None)
        <> Some "original"
      then failf "attribute snapshot missing";
      if
        (match node_at d 1 with Some n -> n.text | None -> None)
        <> Some "text"
      then failf "text snapshot missing"

let test_shared_fixtures () =
  let fixture = read_fixture () in
  let http = member "http-0.9" fixture in
  let requests = list (member "requests" http) in
  List.iter
    (fun row ->
      let addr = string (member "address" row) in
      let request_wire = hex (string (member "wire_hex" row)) in
      (match encode_http09_request addr with
      | Ok actual when actual = "GET " ^ addr ^ "\r\n" -> ()
      | Ok actual -> failf "fixture encoder mismatch for %S: got %S" addr actual
      | Error e ->
          failf "fixture encoder rejected %S: %s" addr
            (match e.kind with Invalid_address -> "address" | _ -> "other"));
      match parse_http09_request request_wire with
      | Ok actual when actual = addr -> ()
      | _ -> failf "fixture parser mismatch")
    requests;
  let responses = list (member "responses" http) in
  List.iter
    (fun row ->
      let wire = hex (string (member "wire_hex" row)) in
      let expected = string (member "body" row) in
      match decode_http09_response wire with
      | Ok actual when actual = expected -> ()
      | _ -> failf "fixture response mismatch")
    responses;
  List.iter
    (fun row ->
      let source = string (member "source" row) in
      match parse_html_tags1992 source with
      | Error _ -> failf "HTML fixture rejected"
      | Ok doc ->
          if
            actual_tree doc <> List.map expected_tree (list (member "tree" row))
          then failf "HTML fixture tree mismatch: %s" (string (member "id" row)))
    (list (member "html-tags-1992" fixture));
  List.iter
    (fun row ->
      let address = string (member "address" row) in
      (match encode_http09_request address with
      | Ok wire when wire = hex (string (member "request_hex" row)) -> ()
      | _ -> failf "exchange request mismatch");
      let response = hex (string (member "response_hex" row)) in
      match decode_http09_response response with
      | Error _ -> failf "exchange response rejected"
      | Ok body -> (
          match parse_html_tags1992 body with
          | Error _ -> failf "exchange HTML rejected"
          | Ok doc ->
              if
                actual_tree doc
                <> List.map expected_tree (list (member "tree" row))
              then failf "exchange HTML tree mismatch"))
    (list (member "exchanges" fixture))

let test_actual_pbt_runner_and_negative_control () =
  let open Coding_adventures_test_bootstrap in
  let cases = ref 0 in
  let options =
    { Types.default_options with num_tests = 900; ci = Types.Ci_on }
  in
  let gen = Gen.bytes 0 32 in
  let verdict =
    Runner.check ~seed:0x485745423230L gen options (fun input ->
        incr cases;
        let ending = if String.length input mod 2 = 0 then "\n" else "\r\n" in
        let framed = "GET " ^ input ^ ending in
        let check wire =
          match (model_request wire, parse_http09_request wire) with
          | Ok expected, Ok actual -> expected = actual
          | Error (kind, offset), actual -> expected_error kind offset actual
          | Ok _, Error _ -> false
        in
        check input && check framed)
  in
  if not verdict.passed then
    failf "VER05q runner property failed: %s"
      (Option.value verdict.message ~default:"no message");
  check_int "actual generated property cases" 900 !cases;
  let control =
    Runner.check ~seed:7L
      (Gen.constant ~canon:(fun _ -> Val.Nil) 1)
      { options with num_tests = 1 }
      (fun _ -> false)
  in
  if control.passed || control.failure_id <> Some "property-counterexample" then
    failf "VER05q negative control was not detected"

let () =
  Alcotest.run "historical-web assurance"
    [
      ( "wire",
        [
          tc "exhaustive framed requests and all-octet responses"
            test_exhaustive_wire;
        ] );
      ( "unicode",
        [
          tc "all one and two byte HTML inputs" test_short_html_utf8_domain;
          tc "all Unicode scalars and invalid byte offsets"
            test_all_unicode_scalars_and_invalid_offsets;
        ] );
      ( "arena",
        [
          tc "deep, wide and ownership invariants" test_flat_arena_and_ownership;
        ] );
      ("fixtures", [ tc "shared historical-web vectors" test_shared_fixtures ]);
      ( "pbt",
        [
          tc "actual VER05q property runner and negative control"
            test_actual_pbt_runner_and_negative_control;
        ] );
    ]

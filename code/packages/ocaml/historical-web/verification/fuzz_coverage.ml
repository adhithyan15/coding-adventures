(* Test-only bounded mutations against the actual parser exports. Bisect is
   read directly from its active runtime; no production instrumentation API is
   introduced. *)
open Coding_adventures_historical_web

type snapshot = { points : int array; counts : int array }

let failf fmt = Printf.ksprintf (fun message -> failwith message) fmt

let snapshot () =
  let coverage = Lazy.force Bisect_common.coverage in
  let found =
    Hashtbl.fold
      (fun _ (file : Bisect_common.instrumented_file) acc ->
        if
          Filename.basename file.filename
          = "coding_adventures_historical_web.ml"
        then
          { points = Array.copy file.points; counts = Array.copy file.counts }
          :: acc
        else acc)
      coverage []
  in
  match found with
  | [ x ] -> x
  | _ ->
      failf "expected exactly one instrumented historical-web module, got %d"
        (List.length found)

let changed_points before after =
  if before.points <> after.points then
    failwith "Bisect point table changed during process";
  let found = ref [] in
  Array.iteri
    (fun i now -> if before.counts.(i) = 0 && now > 0 then found := i :: !found)
    after.counts;
  List.rev !found

let bytes n = String.make 1 (Char.chr (n land 255))

let expected_request wire =
  let prefix = "GET " in
  let rec prefix_error i =
    if i = 4 then None
    else if i >= String.length wire || wire.[i] <> prefix.[i] then
      Some (if i < String.length wire then i else String.length wire)
    else prefix_error (i + 1)
  in
  match prefix_error 0 with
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

let check_request wire =
  let expected = expected_request wire and actual = parse_http09_request wire in
  match (expected, actual) with
  | Ok x, Ok y when x = y -> ()
  | Error (kind, offset), Error error
    when kind = error.kind && offset = error.offset ->
      ()
  | _ -> failwith "HTTP request parser diverged from independent byte oracle"

let run_http_variants address =
  check_request address;
  let ending = if String.length address land 1 = 0 then "\n" else "\r\n" in
  check_request ("GET " ^ address ^ ending)

let check_response bytes =
  let rec oracle i =
    if i = String.length bytes then Ok bytes
    else if Char.code bytes.[i] > 0x7f then Error (Invalid_response, Some i)
    else oracle (i + 1)
  in
  let expected = oracle 0 and actual = decode_http09_response bytes in
  match (expected, actual) with
  | Ok x, Ok y when x = y -> ()
  | Error (kind, offset), Error error
    when kind = error.kind && offset = error.offset ->
      ()
  | _ -> failwith "HTTP response decoder diverged from independent byte oracle"

let replace_at source at value =
  let b = Bytes.of_string source in
  Bytes.set b at (Char.chr (value land 255));
  Bytes.unsafe_to_string b

let mutate source n =
  let len = String.length source in
  let choice = n mod 5 in
  if choice = 0 && len > 0 then String.sub source 0 (len - 1)
  else if choice = 1 then source ^ bytes ((n * 73) + 0xff)
  else if choice = 2 then
    if len = 0 then bytes (n + 60)
    else replace_at source (n mod len) ((n * 131) + (n / 7))
  else if choice = 3 then
    let at = if len = 0 then 0 else n mod (len + 1) in
    String.sub source 0 at
    ^ bytes ((n * 29) + 10)
    ^ String.sub source at (len - at)
  else
    let alt =
      [|
        0x00;
        0x09;
        0x0a;
        0x0d;
        0x20;
        0x22;
        0x27;
        0x2f;
        0x3c;
        0x3e;
        0x41;
        0x61;
        0x80;
        0xc0;
        0xff;
      |]
    in
    if len = 0 then bytes alt.(n mod Array.length alt)
    else replace_at source (n mod len) alt.(n mod Array.length alt)

let utf8_error_offset input =
  let length = String.length input in
  let byte i = Char.code input.[i] in
  let continuation i = i < length && byte i >= 0x80 && byte i <= 0xbf in
  let rec scan i =
    if i = length then None
    else
      let first = byte i in
      if first <= 0x7f then scan (i + 1)
      else if first >= 0xc2 && first <= 0xdf then
        if continuation (i + 1) then scan (i + 2) else Some i
      else if first >= 0xe0 && first <= 0xef then
        let second_ok =
          i + 1 < length
          &&
          if first = 0xe0 then byte (i + 1) >= 0xa0 && byte (i + 1) <= 0xbf
          else if first = 0xed then byte (i + 1) >= 0x80 && byte (i + 1) <= 0x9f
          else byte (i + 1) >= 0x80 && byte (i + 1) <= 0xbf
        in
        if second_ok && continuation (i + 2) then scan (i + 3) else Some i
      else if first >= 0xf0 && first <= 0xf4 then
        let second_ok =
          i + 1 < length
          &&
          if first = 0xf0 then byte (i + 1) >= 0x90 && byte (i + 1) <= 0xbf
          else if first = 0xf4 then byte (i + 1) >= 0x80 && byte (i + 1) <= 0x8f
          else byte (i + 1) >= 0x80 && byte (i + 1) <= 0xbf
        in
        if second_ok && continuation (i + 2) && continuation (i + 3) then
          scan (i + 4)
        else Some i
      else Some i
  in
  scan 0

let campaign ~name ~invoke seeds iterations =
  if iterations < 2_500 then
    failwith (name ^ ": fewer than 2,500 actual invocations requested");
  if seeds = [] then failwith (name ^ ": empty seed corpus");
  if List.exists (fun seed -> String.length seed > 4_096) seeds then
    failwith (name ^ ": seed exceeded 4,096-byte campaign cap");
  let corpus = ref seeds in
  let call input =
    let before = snapshot () in
    invoke input;
    let after = snapshot () in
    changed_points before after
  in
  ignore (call (List.hd seeds));
  let no_op_before = snapshot () in
  invoke (List.hd seeds);
  let no_op_after = snapshot () in
  if changed_points no_op_before no_op_after <> [] then
    failwith (name ^ ": negative control unexpectedly found coverage novelty");
  let novel = Hashtbl.create 32 in
  let reached = Hashtbl.create 64 in
  for i = 0 to iterations - 1 do
    let parent = List.nth !corpus (i mod List.length !corpus) in
    let candidate = mutate parent i in
    if String.length candidate > 4_096 then
      failwith (name ^ ": input exceeded 4,096-byte campaign cap");
    let points = call candidate in
    if points <> [] then (
      List.iter (fun point -> Hashtbl.replace reached point ()) points;
      let key = Digest.to_hex (Digest.string candidate) in
      if not (Hashtbl.mem novel key) then (
        Hashtbl.add novel key ();
        if List.length !corpus < 128 then corpus := candidate :: !corpus));
    if List.length !corpus > 128 then
      failwith (name ^ ": corpus exceeded 128-entry cap")
  done;
  if Hashtbl.length reached = 0 then
    failwith (name ^ ": no new instrumented point discovered");
  (iterations, List.length !corpus, Hashtbl.length novel, Hashtbl.length reached)

let validate_arena document =
  let count = node_count document and attrs = attribute_count document in
  let seen = Array.make count false and attr_seen = Array.make attrs false in
  let pending = ref [ (-1, first_root document) ] in
  while !pending <> [] do
    let parent, first = List.hd !pending in
    pending := List.tl !pending;
    let index = ref first in
    while !index >= 0 do
      if !index >= count || seen.(!index) then
        failwith "fuzz HTML invalid/cyclic arena link";
      seen.(!index) <- true;
      let n = Option.get (node_at document !index) in
      if n.parent_index <> parent then failwith "fuzz HTML parent mismatch";
      if n.attribute_count = 0 then (
        if n.first_attribute_index <> -1 then
          failwith "fuzz HTML empty attr partition mismatch")
      else (
        if
          n.first_attribute_index < 0
          || n.first_attribute_index + n.attribute_count > attrs
        then failwith "fuzz HTML attr partition out of range";
        for
          i = n.first_attribute_index
          to n.first_attribute_index + n.attribute_count - 1
        do
          if attr_seen.(i) then failwith "fuzz HTML overlapping attr partitions";
          attr_seen.(i) <- true
        done);
      if n.kind = Element then
        pending := (!index, n.first_child_index) :: !pending;
      index := n.next_sibling_index
    done
  done;
  if Array.exists not seen || Array.exists not attr_seen then
    failwith "fuzz HTML arena has unreachable items"

let assert_campaign name result =
  let mutations, corpus, novel_inputs, novel_points = result in
  Alcotest.(check bool)
    (name ^ " ran at least 2,500 mutations")
    true (mutations >= 2_500);
  Alcotest.(check bool)
    (name ^ " retained bounded corpus")
    true
    (corpus > 0 && corpus <= 128);
  Alcotest.(check bool)
    (name ^ " admitted novel inputs and counters")
    true
    (novel_inputs > 0 && novel_points > 0)

let test_request_campaign () =
  let result =
    campaign ~name:"http-0.9 request parser, raw and forced frames"
      ~invoke:run_http_variants
      [ "/"; "/index"; "x"; ""; " \r\n"; "GET /"; "\x80" ]
      2_750
  in
  assert_campaign "request parser" result

let test_response_campaign () =
  let result =
    campaign ~name:"http-0.9 response decoder" ~invoke:check_response
      [ ""; "A"; "\r\n"; "\x00"; "\x7f"; "\x80"; "\xff" ]
      2_750
  in
  assert_campaign "response decoder" result

let test_html_campaign () =
  let html_seeds =
    [
      "";
      "<";
      "</a>";
      "<a href='x'>x</a>";
      "<!-- c -->x";
      "<ul><li>a<li>b</ul>";
      "<xmp><b>x</b></xmp>z";
      "<plaintext><b>";
      "<a href='x' broken >y</a>";
      "<!DOCTYPE html>";
    ]
  in
  let result =
    campaign ~name:"html-tags-1992 parser"
      ~invoke:(fun input ->
        match (utf8_error_offset input, parse_html_tags1992 input) with
        | None, Ok d -> validate_arena d
        | Some offset, Error e
          when e.kind = Invalid_unicode && e.offset = Some offset ->
            ()
        | None, Error _ ->
            failwith "valid UTF-8 mutation rejected by HTML parser"
        | Some offset, _ ->
            failf "HTML UTF-8 oracle offset mismatch: expected %d" offset)
      html_seeds 2_750
  in
  assert_campaign "HTML parser" result

let () =
  Alcotest.run "historical-web coverage-guided mutations"
    [
      ( "HTTP request parser",
        [
          Alcotest.test_case "raw and forced frames" `Quick
            test_request_campaign;
        ] );
      ( "HTTP response decoder",
        [ Alcotest.test_case "byte oracle" `Quick test_response_campaign ] );
      ( "HTML parser",
        [
          Alcotest.test_case "UTF-8 oracle and arena" `Quick test_html_campaign;
        ] );
    ]

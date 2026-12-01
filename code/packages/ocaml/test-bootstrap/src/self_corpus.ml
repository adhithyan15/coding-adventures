(* Self-corpus evaluator for code/specs/fixtures/test-bootstrap-v1/cases.tfv
   (TF01 §4). *)

exception Malformed of string

let max_u64 = Bigint.sub (Bigint.pow2 64) Bigint.one

let get_field (record : Tfv.record) name =
  match List.assoc_opt name record.fields with
  | Some v -> v
  | None -> raise (Malformed (Printf.sprintf "missing field %S" name))

let get_text record name =
  match get_field record name with
  | Tfv.Text s -> s
  | _ -> raise (Malformed (Printf.sprintf "expected text for field %S" name))

let get_bool record name =
  match get_field record name with
  | Tfv.Bool b -> b
  | _ -> raise (Malformed (Printf.sprintf "expected bool for field %S" name))

let get_bytes record name =
  match get_field record name with
  | Tfv.Bytes b -> b
  | _ -> raise (Malformed (Printf.sprintf "expected bytes for field %S" name))

let as_u64_bigint context z =
  if Bigint.compare z Bigint.zero < 0 || Bigint.compare z max_u64 > 0 then
    raise (Malformed (Printf.sprintf "%s out of u64 range" context));
  z

let get_u64_bigint record name =
  match get_field record name with
  | Tfv.Int z -> as_u64_bigint (Printf.sprintf "field %S" name) z
  | _ -> raise (Malformed (Printf.sprintf "expected int for field %S" name))

let get_list record name =
  match get_field record name with
  | Tfv.List xs -> xs
  | _ -> raise (Malformed (Printf.sprintf "expected list for field %S" name))

let get_u64_list record name =
  List.map
    (function
      | Tfv.Int z -> as_u64_bigint "list item" z
      | _ -> raise (Malformed "expected int item in list"))
    (get_list record name)

let get_text_list record name =
  List.map
    (function
      | Tfv.Text s -> s
      | _ -> raise (Malformed "expected text item in list"))
    (get_list record name)

let agree ok detail =
  if ok then Verdict.Pass
  else
    Verdict.Fail
      {
        failure_id = "corpus-mismatch";
        message = "disagrees with the corpus: " ^ detail ();
      }

let expect_verdict record got =
  let want = get_text record "verdict" in
  let matches =
    match (got, want) with
    | Verdict.Pass, "pass" -> true
    | Verdict.Fail { failure_id; _ }, "fail" ->
        String.equal failure_id (get_text record "failure_id")
    | _, ("pass" | "fail") -> false
    | _ -> raise (Malformed (Printf.sprintf "unknown verdict %S" want))
  in
  agree matches (fun () ->
      let said =
        match got with
        | Verdict.Pass -> "pass"
        | Verdict.Fail { failure_id; message } ->
            Printf.sprintf "fail (%s: %s)" failure_id message
      in
      Printf.sprintf "corpus expects %s, the core said %s" want said)

let check_record ctx record =
  try
    match get_text record "op" with
    | "deep_equal" ->
        let actual = get_field record "actual" in
        let expected = get_field record "expected" in
        expect_verdict record (Harness.ctx_deep_equal ctx actual expected)
    | "error_is" ->
        let raised =
          match get_field record "raised" with
          | Tfv.Null -> None
          | Tfv.Text s -> Some s
          | _ -> raise (Malformed "raised must be null or text")
        in
        let expected_id = get_text record "expected" in
        expect_verdict record (Harness.ctx_error_is ctx raised expected_id)
    | "failure_id_valid" ->
        let input = get_text record "input" in
        let expected_valid = get_bool record "valid" in
        let actual_valid = Verdict.is_registered_failure_id input in
        agree (actual_valid = expected_valid) (fun () ->
            Printf.sprintf "failure_id %S valid=%b, expected %b" input
              actual_valid expected_valid)
    | "splitmix64" ->
        let seed = Bigint.to_int64_wrap (get_u64_bigint record "seed") in
        let want = get_u64_list record "outputs" in
        let rng = Prng.create seed in
        let got = List.map (fun _ -> Bigint.of_uint64 (Prng.next_u64 rng)) want in
        agree
          (List.equal Bigint.equal got want)
          (fun () -> "splitmix64 outputs mismatch")
    | "fnv1a64" ->
        let input = get_bytes record "input" in
        let want = get_u64_bigint record "hash" in
        let got = Bigint.of_uint64 (Prng.fnv1a64 input) in
        agree (Bigint.equal got want) (fun () ->
            Printf.sprintf "got %s, want %s" (Bigint.to_string got)
              (Bigint.to_string want))
    | "shuffle" ->
        let seed = Bigint.to_int64_wrap (get_u64_bigint record "seed") in
        let ids = get_text_list record "ids" in
        let want = get_text_list record "order" in
        let got = Prng.shuffle_order seed ids in
        agree
          (List.equal String.equal got want)
          (fun () -> "shuffle order mismatch")
    | "sub_seed" ->
        let seed = Bigint.to_int64_wrap (get_u64_bigint record "seed") in
        let test_id = get_text record "test_id" in
        let want = get_u64_bigint record "sub_seed" in
        let got = Bigint.of_uint64 (Prng.sub_seed seed test_id) in
        agree (Bigint.equal got want) (fun () ->
            Printf.sprintf "got %s, want %s" (Bigint.to_string got)
              (Bigint.to_string want))
    | "tfv_reject" -> (
        let text = get_text record "text" in
        match Tfv.parse_file text with
        | Error _ -> Verdict.Pass
        | Ok _ ->
            Verdict.Fail
              {
                failure_id = "corpus-mismatch";
                message = "the parser accepted a text it must reject";
              })
    | op -> raise (Malformed (Printf.sprintf "unknown op %S" op))
  with Malformed msg ->
    Verdict.Fail { failure_id = "corpus-malformed"; message = msg }

let build_suite records =
  let suite = Harness.create_suite () in
  List.iter
    (fun (record : Tfv.record) ->
      Harness.add suite record.id (fun ctx -> check_record ctx record))
    records;
  suite

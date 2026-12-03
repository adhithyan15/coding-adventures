(* TF01r unit, contract, matcher, negative-control, and 85-case self-corpus
   tests. *)

open Coding_adventures_test_bootstrap

let tc name fn = Alcotest.test_case name `Quick fn
let check_b = Alcotest.(check bool)
let check_i = Alcotest.(check int)
let check_s = Alcotest.(check string)

let contains haystack needle =
  let hlen = String.length haystack and nlen = String.length needle in
  if nlen = 0 then true
  else if nlen > hlen then false
  else
    let rec at i =
      if i + nlen > hlen then false
      else if String.sub haystack i nlen = needle then true
      else at (i + 1)
    in
    at 0

let fixture_rel =
  List.fold_left Filename.concat "code"
    [ "specs"; "fixtures"; "test-bootstrap-v1"; "cases.tfv" ]

let find_cases_tfv () =
  let rec walk remaining dir =
    let candidate = Filename.concat dir fixture_rel in
    if Sys.file_exists candidate then candidate
    else if remaining <= 0 then
      Alcotest.fail "could not locate test-bootstrap-v1/cases.tfv"
    else
      let parent = Filename.dirname dir in
      if String.equal parent dir then
        Alcotest.fail "could not locate test-bootstrap-v1/cases.tfv"
      else walk (remaining - 1) parent
  in
  walk 16 (Sys.getcwd ())

let test_tfv_ast_and_roundtrip () =
  let doc =
    "tfv 1\n\
     # comment with CR inside is ignored\r\n\n\
     rec/1 R4 Ka N Kb T Kc F Kd I-42\n\
     rec/2 R3 Ka D0000000000000000 Kb D8000000000000000 Kc D7ff0000000000001\n\
     rec.3 R4 Ka X Kb X00ff Kc S Kd S68c3a96c6c6f\n\
     rec_4 R2 Ka L2 I1 M1 S6b Xff Kb M2 S61 I1 S62 L0\n"
  in
  match Tfv.parse_file doc with
  | Error e -> Alcotest.fail ("unexpected parse error: " ^ e)
  | Ok recs ->
      check_i "4 records" 4 (List.length recs);
      let r1 = List.nth recs 0 in
      check_s "rec/1 id" "rec/1" r1.id;
      check_b "encode_record roundtrip 1" true
        (Tfv.encode_record r1 = "rec/1 R4 Ka N Kb T Kc F Kd I-42");
      let r2 = List.nth recs 1 in
      check_b "encode_record roundtrip 2" true
        (Tfv.encode_record r2
       = "rec/2 R3 Ka D0000000000000000 Kb D8000000000000000 Kc \
          D7ff0000000000001");
      let r3 = List.nth recs 2 in
      check_b "encode_record roundtrip 3" true
        (Tfv.encode_record r3 = "rec.3 R4 Ka X Kb X00ff Kc S Kd S68c3a96c6c6f");
      let r4 = List.nth recs 3 in
      check_b "encode_record roundtrip 4" true
        (Tfv.encode_record r4
       = "rec_4 R2 Ka L2 I1 M1 S6b Xff Kb M2 S61 I1 S62 L0");
      let reencoded = Tfv.encode_file recs in
      check_b "re-parse matches" true
        (match Tfv.parse_file reencoded with
        | Ok recs2 ->
            List.length recs = List.length recs2
            && List.for_all2
                 (fun (a : Tfv.record) (b : Tfv.record) ->
                   String.equal a.id b.id
                   && List.length a.fields = List.length b.fields
                   && List.for_all2
                        (fun (k1, v1) (k2, v2) ->
                          String.equal k1 k2 && Tfv.values_equal v1 v2)
                        a.fields b.fields)
                 recs recs2
        | Error _ -> false)

let test_tfv_f64_and_equality () =
  let pos_zero = Tfv.f64_bits_of_float 0.0 in
  let neg_zero = Tfv.f64_bits_of_float (-0.0) in
  let nan1 = Tfv.f64_bits_of_float Float.nan in
  let nan2 = 0x7ff0_0000_0000_0001L in
  let neg_nan = 0xfff8_0000_0000_1234L in
  let inf_pos = Tfv.f64_bits_of_float Float.infinity in
  let inf_neg = Tfv.f64_bits_of_float Float.neg_infinity in
  check_b "pos_zero <> neg_zero" false (Tfv.f64_equal pos_zero neg_zero);
  check_b "nan1 = nan2" true (Tfv.f64_equal nan1 nan2);
  check_b "nan1 = neg_nan" true (Tfv.f64_equal nan1 neg_nan);
  check_b "inf_pos <> inf_neg" false (Tfv.f64_equal inf_pos inf_neg);
  check_b "roundtrip 1.5" true
    (Tfv.float_of_f64_bits (Tfv.f64_bits_of_float 1.5) = 1.5);
  check_s "hex_of_string" "00ff61" (Tfv.hex_of_string "\x00\xffa");
  check_b "int <> f64" false
    (Tfv.values_equal (Tfv.Int Bigint.one)
       (Tfv.F64 (Tfv.f64_bits_of_float 1.0)));
  check_b "bytes <> text" false
    (Tfv.values_equal (Tfv.Bytes "a") (Tfv.Text "a"));
  check_b "map order ignored" true
    (Tfv.values_equal
       (Tfv.Map
          [ (Tfv.Text "a", Tfv.Int Bigint.one); (Tfv.Text "b", Tfv.Bool true) ])
       (Tfv.Map
          [ (Tfv.Text "b", Tfv.Bool true); (Tfv.Text "a", Tfv.Int Bigint.one) ]));
  check_b "map size differs" false
    (Tfv.values_equal
       (Tfv.Map [ (Tfv.Text "a", Tfv.Int Bigint.one) ])
       (Tfv.Map []));
  check_b "constructed map dup keys unequal" false
    (Tfv.values_equal
       (Tfv.Map
          [
            (Tfv.Int Bigint.one, Tfv.Null); (Tfv.Int Bigint.one, Tfv.Bool true);
          ])
       (Tfv.Map
          [ (Tfv.Int Bigint.one, Tfv.Null); (Tfv.Int Bigint.one, Tfv.Null) ]))

let test_tfv_reject_and_encoder_errors () =
  let rejects =
    [
      ("bom", "\xef\xbb\xbftfv 1\n");
      ("single newline", "\n");
      ("crlf header", "tfv 1\r\n");
      ("leading space", "tfv 1\n r R0\n");
      ("tab", "tfv 1\nr\tR0\n");
      ("nbsp", "tfv 1\nr R1 Ka I1\xc2\xa0\n");
      ("overlong utf8", "tfv 1\nr R1 Ka Sc080\n");
      ("surrogate utf8", "tfv 1\nr R1 Ka Seda080\n");
      ("above u10ffff", "tfv 1\nr R1 Ka Sf4908080\n");
      ("truncated utf8", "tfv 1\nr R1 Ka Se282\n");
      ("stray cont utf8", "tfv 1\nr R1 Ka S80\n");
      ("neg 1001 digits", "tfv 1\nr R1 Ka I-" ^ String.make 1001 '9' ^ "\n");
      ("T with body", "tfv 1\nr R1 Ka T1\n");
      ("F with body", "tfv 1\nr R1 Ka F1\n");
      ("empty token", "tfv 1\n \n");
      ("R negative", "tfv 1\nr R-1\n");
      ("R plus", "tfv 1\nr R+1\n");
      ("map missing val", "tfv 1\nr R1 Ka M1 I1\n");
    ]
  in
  List.iter
    (fun (name, doc) -> check_b (name ^ " rejected") false (Tfv.valid doc))
    rejects;
  (* NUL and noncharacters U+FFFE / U+FFFF are valid UTF-8 in S. *)
  check_b "nul and noncharacters valid" true
    (Tfv.valid "tfv 1\nr R1 Ka S00efbfbeefbfbf\n");
  check_b "neg 1000 digits valid" true
    (Tfv.valid ("tfv 1\nr R1 Ka I-" ^ String.make 1000 '9' ^ "\n"));
  (* Mixed 64-deep list+map valid vs 65-deep invalid *)
  let mixed d =
    String.concat " "
      (List.init d (fun i -> if i mod 2 = 0 then "L1" else "M1 N"))
    ^ " N"
  in
  check_b "64 mixed valid" true
    (Tfv.valid ("tfv 1\nr R1 Ka " ^ mixed 64 ^ "\n"));
  check_b "65 mixed invalid" false
    (Tfv.valid ("tfv 1\nr R1 Ka " ^ mixed 65 ^ "\n"));
  (* Encoder argument errors *)
  let expect_arg_err fn =
    match fn () with
    | _ -> Alcotest.fail "expected Error.Argument_error"
    | exception Error.Argument_error _ -> ()
  in
  expect_arg_err (fun () -> Tfv.encode_record { id = "bad id"; fields = [] });
  expect_arg_err (fun () ->
      Tfv.encode_record { id = "ok"; fields = [ ("Bad", Tfv.Null) ] });
  expect_arg_err (fun () ->
      Tfv.encode_record
        { id = "ok"; fields = [ ("a", Tfv.Null); ("a", Tfv.Bool true) ] });
  expect_arg_err (fun () ->
      Tfv.encode_file
        [ { id = "dup"; fields = [] }; { id = "dup"; fields = [] } ])

let test_verdict_and_prng () =
  check_i "15 registered failure ids" 15
    (List.length Verdict.registered_failure_ids);
  List.iter
    (fun id -> check_b id true (Verdict.is_registered_failure_id id))
    [
      "not-deep-equal";
      "no-error";
      "wrong-error";
      "panic";
      "corpus-mismatch";
      "corpus-malformed";
      "property-counterexample";
      "property-exhausted";
      "property-timeout";
      "property-panic";
      "fuzz-crash";
      "fuzz-timeout";
      "fuzz-oom";
      "fuzz-leak";
      "fuzz-panic";
    ];
  List.iter
    (fun id ->
      check_b ("bad:" ^ id) false (Verdict.is_registered_failure_id id))
    [ ""; "PANIC"; "panic "; "panic\nok 1 - x"; "unknown" ];
  check_b "deep_equal pass" true
    (Verdict.deep_equal (Tfv.Int Bigint.one) (Tfv.Int Bigint.one) = Verdict.Pass);
  (match Verdict.deep_equal (Tfv.Bool false) (Tfv.Bool true) with
  | Verdict.Fail { failure_id; message } ->
      check_s "not-deep-equal id" "not-deep-equal" failure_id;
      check_s "not-deep-equal msg" "expected T, got F" message
  | Verdict.Pass -> Alcotest.fail "expected fail");
  (match Verdict.error_is None "E1" with
  | Verdict.Fail { failure_id; message } ->
      check_s "no-error id" "no-error" failure_id;
      check_b "no-error msg" true (contains message "\"E1\"")
  | Verdict.Pass -> Alcotest.fail "expected fail");
  check_b "error_is match" true
    (Verdict.error_is (Some "E1") "E1" = Verdict.Pass);
  (match Verdict.error_is (Some "E2") "E1" with
  | Verdict.Fail { failure_id; message } ->
      check_s "wrong-error id" "wrong-error" failure_id;
      check_b "wrong-error msg" true
        (contains message "\"E1\"" && contains message "\"E2\"")
  | Verdict.Pass -> Alcotest.fail "expected fail");
  (* bounded_strict range checks *)
  let rng = Prng.create 7L in
  check_b "bounded_strict(1)" true (Prng.bounded_strict rng 1L = 0L);
  let _ = Prng.bounded_strict rng 0x1_0000_0000L in
  List.iter
    (fun bad ->
      try
        ignore (Prng.bounded_strict rng bad);
        Alcotest.fail "expected Argument_error"
      with Error.Argument_error _ -> ())
    [ 0L; -1L; 0x1_0000_0001L ];
  (* UTF-8 byte-order sort (supplementary U+10000 is 0xF0... > BMP U+E000 0xEE...) *)
  let sorted = Prng.shuffle_order 0L [ "\xee\x80\x80"; "\xf0\x90\x80\x80" ] in
  check_i "shuffle len" 2 (List.length sorted)

let test_harness_cli_and_contracts () =
  (* parse_args *)
  let o0 = Harness.parse_args [] in
  check_b "default opts" true (o0.seed = 0L && not o0.sabotage);
  let o1 =
    Harness.parse_args
      [
        "--seed";
        "007";
        "--nocapture";
        "--seed";
        "18446744073709551615";
        "--sabotage";
        "always-pass";
      ]
  in
  check_b "last seed and sabotage" true (o1.seed = -1L && o1.sabotage);
  let o2 = Harness.parse_args [ "--seed"; String.make 30 '0' ^ "42" ] in
  check_b "many leading zeros" true (o2.seed = 42L);
  List.iter
    (fun bad_args ->
      try
        ignore (Harness.parse_args bad_args);
        Alcotest.fail "expected Usage_error"
      with Harness.Usage_error _ -> ())
    [
      [ "--seed" ];
      [ "--seed"; "" ];
      [ "--seed"; "-1" ];
      [ "--seed"; "1a" ];
      [ "--seed"; "18446744073709551616" ];
      [ "--seed"; "100000000000000000000" ];
      [ "--sabotage" ];
      [ "--sabotage"; "nope" ];
      [ "--unknown" ];
      [ "positional" ];
    ];
  (* Empty suite *)
  let empty = Harness.create_suite () in
  let out_buf = Buffer.create 128 and err_buf = Buffer.create 64 in
  let s_empty =
    Harness.run empty
      ~write_out:(Buffer.add_string out_buf)
      ~flush_out:(fun () -> ())
      ~write_err:(Buffer.add_string err_buf)
  in
  check_i "empty exit 0" 0 (Harness.exit_code s_empty);
  check_s "empty TAP" "TAP version 14\n# tf-lane: ocaml\n# tf-seed: 0\n1..0\n"
    (Buffer.contents out_buf);
  (* Registration bail-out *)
  let bad_suite = Harness.create_suite () in
  let ran = ref false in
  Harness.add bad_suite "bad id" (fun _ ->
      ran := true;
      Verdict.Pass);
  Harness.add bad_suite "dup" (fun _ ->
      ran := true;
      Verdict.Pass);
  Harness.add bad_suite "dup" (fun _ ->
      ran := true;
      Verdict.Pass);
  let b_buf = Buffer.create 128 in
  let s_bad =
    Harness.run bad_suite ~write_out:(Buffer.add_string b_buf)
      ~flush_out:(fun () -> ())
  in
  check_b "did not run" false !ran;
  check_b "bailed" true s_bad.bailed;
  check_i "bailed exit 1" 1 (Harness.exit_code s_bad);
  check_b "no plan on bail" false (contains (Buffer.contents b_buf) "1..");
  check_b "has Bail out!" true (contains (Buffer.contents b_buf) "Bail out!");
  (* Plan flushed BEFORE first test executes + panic containment + sub-seed *)
  let suite = Harness.create_suite () in
  let out = Buffer.create 256 and err = Buffer.create 128 in
  let saw_plan_before_test = ref false in
  let secret = "SECRET_INPUT_LEAK" in
  let module E = struct
    exception Custom_secret of string
  end in
  Printexc.register_printer (function
    | E.Custom_secret msg -> Some ("PRINTER_RAN:" ^ msg)
    | _ -> None);
  Harness.add suite "a" (fun ctx ->
      saw_plan_before_test := contains (Buffer.contents out) "1..3\n";
      check_b "sub_seed matches" true (ctx.seed = Prng.sub_seed 42L "a");
      Verdict.Pass);
  Harness.add suite "b" (fun _ -> raise (E.Custom_secret secret));
  Harness.add suite "c" (fun ctx ->
      Harness.ctx_deep_equal ctx (Tfv.Int Bigint.one) (Tfv.Int Bigint.zero));
  let s =
    Harness.run
      ~options:{ seed = 42L; sabotage = false }
      ~write_out:(Buffer.add_string out)
      ~flush_out:(fun () -> ())
      ~write_err:(Buffer.add_string err) suite
  in
  check_b "plan flushed upfront" true !saw_plan_before_test;
  check_i "passed 1" 1 s.passed;
  check_i "failed 2" 2 s.failed;
  check_b "not bailed" false s.bailed;
  let tap = Buffer.contents out in
  check_b "no secret in TAP" false (contains tap secret);
  check_b "no printer in TAP" false (contains tap "PRINTER_RAN");
  check_b "no secret in stderr" false (contains (Buffer.contents err) secret);
  check_b "panic failure_id" true (contains tap "failure_id: \"panic\"");
  (* Invalid failure_id at TAP serialization boundary *)
  let rec find_mid_seed s =
    match Prng.shuffle_order s [ "01-ok"; "02-bad"; "03-never" ] with
    | [ _; "02-bad"; _ ] -> s
    | _ -> find_mid_seed (Int64.add s 1L)
  in
  let mid_seed = find_mid_seed 0L in
  let inv_suite = Harness.create_suite () in
  let ran_after_invalid = ref false in
  Harness.add inv_suite "01-ok" (fun _ -> Verdict.Pass);
  Harness.add inv_suite "02-bad" (fun _ ->
      Verdict.Fail
        { failure_id = "unregistered-id-xyz"; message = "secret-bad-message" });
  Harness.add inv_suite "03-never" (fun _ ->
      ran_after_invalid := true;
      Verdict.Pass);
  let inv_buf = Buffer.create 256 in
  let inv_s =
    Harness.run ~options:{ seed = mid_seed; sabotage = false } inv_suite
      ~write_out:(Buffer.add_string inv_buf) ~flush_out:(fun () -> ())
  in
  let inv_tap = Buffer.contents inv_buf in
  check_b "bailed on invalid failure id" true inv_s.bailed;
  check_i "prior passed kept" 1 inv_s.passed;
  check_i "malformed not counted" 0 inv_s.failed;
  check_b "stopped early" false !ran_after_invalid;
  check_b "bail line present" true
    (contains inv_tap "Bail out! invalid failure id\n");
  check_b "offending id not printed" false
    (contains inv_tap "unregistered-id-xyz");
  check_b "offending msg not printed" false
    (contains inv_tap "secret-bad-message");
  (* Output safety: every U+0000..U+2FFF scalar in failure message *)
  let all_scalars = Buffer.create 16384 in
  for cp = 0 to 0x2FFF do
    if Uchar.is_valid cp then
      Buffer.add_utf_8_uchar all_scalars (Uchar.of_int cp)
  done;
  Buffer.add_utf_8_uchar all_scalars (Uchar.of_int 0xFEFF);
  Buffer.add_string all_scalars "\xFF\nok 1 - forged\n";
  let quoted = Harness.yaml_quote (Buffer.contents all_scalars) in
  check_b "yaml_quote single line" false
    (String.contains quoted '\n' || String.contains quoted '\r');
  check_b "yaml_quote quoted" true
    (quoted.[0] = '"' && quoted.[String.length quoted - 1] = '"');
  (* run_main_with exit codes *)
  let rc_usage =
    Harness.run_main_with
      ~write_out:(fun _ -> Alcotest.fail "stdout must stay empty on usage err")
      ~flush_out:(fun () -> ())
      ~write_err:(fun _ -> ())
      suite [ "--bad" ]
  in
  check_i "usage exit 2" 2 rc_usage;
  let rc_io =
    Harness.run_main_with
      ~write_out:(fun _ -> raise (Sys_error "Broken pipe"))
      ~flush_out:(fun () -> ())
      ~write_err:(fun _ -> ())
      empty []
  in
  check_i "io error exit 1" 1 rc_io;
  let rc_flush_io =
    Harness.run_main_with
      ~write_out:(fun _ -> ())
      ~flush_out:(fun () -> raise (Sys_error "No space left"))
      ~write_err:(fun _ -> ())
      empty []
  in
  check_i "flush error exit 1" 1 rc_flush_io;
  (* Sys.Break and Out_of_memory propagate out of Harness.run *)
  List.iter
    (fun exn ->
      let s_prop = Harness.create_suite () in
      Harness.add s_prop "boom" (fun _ -> raise exn);
      try
        ignore
          (Harness.run s_prop
             ~write_out:(fun _ -> ())
             ~flush_out:(fun () -> ()));
        Alcotest.fail "expected propagation"
      with e -> check_b "same exn" true (e == exn || e = exn))
    [ Sys.Break; Out_of_memory ]

let test_expect_matchers () =
  let open Expect in
  let expect_fail fn =
    match fn () with
    | () -> Alcotest.fail "expected Assertion_error"
    | exception Assertion_error _ -> ()
  in
  expect 42 |> to_be 42;
  expect 42 |> not_ |> to_be 43;
  expect_fail (fun () -> expect 42 |> to_be 43);
  expect_fail (fun () -> expect 42 |> not_ |> to_be 42);
  let r1 = ref 1 and r2 = ref 1 in
  expect r1 |> to_be_phys r1;
  expect r1 |> not_ |> to_be_phys r2;
  expect Float.nan |> to_be_f64 Float.nan;
  expect (-0.0) |> not_ |> to_be_f64 0.0;
  expect_fail (fun () -> expect (-0.0) |> to_be_f64 0.0);
  expect 5 |> to_equal (fun n -> Tfv.Int (Bigint.of_int n)) 5;
  expect (Tfv.Bytes "a") |> not_ |> to_equal_tfv (Tfv.Text "a");
  expect 5 |> to_strict_equal (fun n -> Tfv.Int (Bigint.of_int n)) 5;
  expect_fail (fun () ->
      expect 5
      |> to_strict_equal
           ~extra_check:(fun _ _ -> false)
           (fun n -> Tfv.Int (Bigint.of_int n))
           5);
  expect true |> to_be_true;
  expect true |> to_be_truthy;
  expect false |> to_be_false;
  expect false |> to_be_falsy;
  expect None |> to_be_null;
  expect None |> to_be_none;
  expect (Some 1) |> to_be_some;
  expect (Some 1) |> not_ |> to_be_none;
  expect (Ok 1) |> to_be_ok;
  expect (Error "e") |> to_be_error;
  expect Float.nan |> to_be_nan;
  expect 1.0 |> not_ |> to_be_nan;
  expect 1.001 |> to_be_close_to ~precision:2 1.0;
  expect 1.05 |> not_ |> to_be_close_to ~precision:2 1.0;
  expect Float.nan |> not_ |> to_be_close_to 1.0;
  (try
     expect 1.0 |> to_be_close_to ~precision:(-1) 1.0;
     Alcotest.fail "expected Argument_error"
   with Error.Argument_error _ -> ());
  expect 5 |> to_be_greater_than 3;
  expect 5 |> to_be_greater_than_or_equal 5;
  expect 3 |> to_be_less_than 5;
  expect 5 |> to_be_less_than_or_equal 5;
  expect 5.0 |> to_be_greater_than_f64 3.0;
  expect 5.0 |> to_be_greater_than_or_equal_f64 5.0;
  expect 3.0 |> to_be_less_than_f64 5.0;
  expect 5.0 |> to_be_less_than_or_equal_f64 5.0;
  expect Float.nan |> not_ |> to_be_greater_than_f64 0.0;
  expect "hello world" |> to_contain_substring "world";
  expect "hello" |> to_contain_substring "";
  expect "hi" |> not_ |> to_contain_substring "hello";
  expect [ 1; 2; 3 ] |> to_contain 2;
  expect [ Tfv.Int Bigint.one ] |> to_contain_tfv (Tfv.Int Bigint.one);
  expect "abc" |> to_have_string_length 3;
  expect [ 1; 2 ] |> to_have_list_length 2;
  expect (fun () -> failwith "bad input") |> to_throw ~substring:"bad";
  expect (fun () -> failwith "bad input") |> to_throw;
  expect (fun () -> ()) |> not_ |> to_throw;
  expect (fun () -> raise Not_found)
  |> to_throw_matching (function Not_found -> true | _ -> false);
  expect_fail (fun () ->
      expect (fun () -> raise Not_found)
      |> to_throw_matching (function Invalid_argument _ -> true | _ -> false));
  expect_fail (fun () ->
      expect (fun () -> ()) |> to_throw_matching (fun _ -> true))

let test_self_corpus_replay_and_sabotage () =
  let path = find_cases_tfv () in
  let text = In_channel.with_open_bin path In_channel.input_all in
  match Tfv.parse_file text with
  | Error e -> Alcotest.fail ("failed to parse cases.tfv: " ^ e)
  | Ok records ->
      check_i "85 corpus records" 85 (List.length records);
      let suite = Self_corpus.build_suite records in
      let out = Buffer.create 4096 in
      let summary =
        Harness.run suite ~write_out:(Buffer.add_string out)
          ~flush_out:(fun () -> ())
      in
      check_i "85/85 passed" 85 summary.passed;
      check_i "0 failed" 0 summary.failed;
      check_b "not bailed" false summary.bailed;
      check_i "exit 0" 0 (Harness.exit_code summary);
      (* Sabotage run *)
      let sab_out = Buffer.create 4096 in
      let sab_summary =
        Harness.run
          ~options:{ seed = 0L; sabotage = true }
          ~write_out:(Buffer.add_string sab_out)
          ~flush_out:(fun () -> ())
          suite
      in
      check_b "sabotage failed" true (sab_summary.failed > 0);
      check_b "sabotage not bailed" false sab_summary.bailed;
      check_i "sabotage exit 1" 1 (Harness.exit_code sab_summary);
      let expected_fail_ids =
        List.filter_map
          (fun (r : Tfv.record) ->
            match
              (List.assoc_opt "op" r.fields, List.assoc_opt "verdict" r.fields)
            with
            | ( Some (Tfv.Text ("deep_equal" | "error_is")),
                Some (Tfv.Text "fail") ) ->
                Some r.id
            | _ -> None)
          records
        |> List.sort String.compare
      in
      let actual_fail_ids =
        List.filter_map
          (fun (o : Harness.outcome) ->
            match o.verdict with
            | Verdict.Fail { failure_id = "corpus-mismatch"; _ } -> Some o.id
            | _ -> None)
          sab_summary.outcomes
        |> List.sort String.compare
      in
      check_b "sabotage caught exact fail set" true
        (List.equal String.equal expected_fail_ids actual_fail_ids);
      (* Malformed & mismatch edge cases *)
      let ctx = { Harness.seed = 0L; sabotage = false } in
      let check_malformed name fields =
        match Self_corpus.check_record ctx { id = name; fields } with
        | Verdict.Fail { failure_id = "corpus-malformed"; _ } -> ()
        | _ -> Alcotest.fail ("expected corpus-malformed for " ^ name)
      in
      check_malformed "no-op" [];
      check_malformed "bad-op-type" [ ("op", Tfv.Null) ];
      check_malformed "unknown-op" [ ("op", Tfv.Text "nope") ];
      check_malformed "bad-verdict"
        [
          ("op", Tfv.Text "deep_equal");
          ("actual", Tfv.Null);
          ("expected", Tfv.Null);
          ("verdict", Tfv.Text "maybe");
        ];
      check_malformed "bad-raised"
        [
          ("op", Tfv.Text "error_is");
          ("raised", Tfv.Int Bigint.one);
          ("expected", Tfv.Text "E");
          ("verdict", Tfv.Text "pass");
        ];
      check_malformed "seed-neg"
        [
          ("op", Tfv.Text "splitmix64");
          ("seed", Tfv.Int (Bigint.of_int (-1)));
          ("outputs", Tfv.List []);
        ];
      check_malformed "seed-huge"
        [
          ("op", Tfv.Text "splitmix64");
          ("seed", Tfv.Int (Bigint.pow2 64));
          ("outputs", Tfv.List []);
        ];
      check_malformed "bad-outputs"
        [
          ("op", Tfv.Text "splitmix64");
          ("seed", Tfv.Int Bigint.zero);
          ("outputs", Tfv.List [ Tfv.Null ]);
        ];
      check_malformed "bad-bool"
        [
          ("op", Tfv.Text "failure_id_valid");
          ("input", Tfv.Text "panic");
          ("valid", Tfv.Null);
        ];
      check_malformed "bad-bytes"
        [
          ("op", Tfv.Text "fnv1a64");
          ("input", Tfv.Text "a");
          ("hash", Tfv.Int Bigint.zero);
        ];
      check_malformed "bad-texts"
        [
          ("op", Tfv.Text "shuffle");
          ("seed", Tfv.Int Bigint.zero);
          ("ids", Tfv.List [ Tfv.Int Bigint.one ]);
          ("order", Tfv.List []);
        ];
      check_malformed "bad-list"
        [
          ("op", Tfv.Text "shuffle");
          ("seed", Tfv.Int Bigint.zero);
          ("ids", Tfv.Null);
          ("order", Tfv.List []);
        ];
      let check_mismatch name fields =
        match Self_corpus.check_record ctx { id = name; fields } with
        | Verdict.Fail { failure_id = "corpus-mismatch"; _ } -> ()
        | _ -> Alcotest.fail ("expected corpus-mismatch for " ^ name)
      in
      check_mismatch "tfv-accepted"
        [ ("op", Tfv.Text "tfv_reject"); ("text", Tfv.Text "tfv 1\n") ];
      check_mismatch "fid-mismatch"
        [
          ("op", Tfv.Text "failure_id_valid");
          ("input", Tfv.Text "panic");
          ("valid", Tfv.Bool false);
        ];
      check_mismatch "sm-mismatch"
        [
          ("op", Tfv.Text "splitmix64");
          ("seed", Tfv.Int Bigint.zero);
          ("outputs", Tfv.List [ Tfv.Int Bigint.zero ]);
        ];
      check_mismatch "fnv-mismatch"
        [
          ("op", Tfv.Text "fnv1a64");
          ("input", Tfv.Bytes "");
          ("hash", Tfv.Int Bigint.zero);
        ];
      check_mismatch "shuffle-mismatch"
        [
          ("op", Tfv.Text "shuffle");
          ("seed", Tfv.Int Bigint.zero);
          ("ids", Tfv.List [ Tfv.Text "a" ]);
          ("order", Tfv.List []);
        ];
      check_mismatch "subseed-mismatch"
        [
          ("op", Tfv.Text "sub_seed");
          ("seed", Tfv.Int Bigint.zero);
          ("test_id", Tfv.Text "a");
          ("sub_seed", Tfv.Int Bigint.zero);
        ]

let suites =
  [
    ( "tfv (TF01r)",
      [
        tc "AST and canonical round-trip" test_tfv_ast_and_roundtrip;
        tc "f64 canonical bits and values_equal" test_tfv_f64_and_equality;
        tc "rejection matrix and encoder errors"
          test_tfv_reject_and_encoder_errors;
      ] );
    ( "verdict and prng (TF01r)",
      [ tc "15-ID vocabulary, verdicts, and shuffle" test_verdict_and_prng ] );
    ( "harness contracts (TF01r)",
      [
        tc "CLI, TAP v14, panic containment, boundary bail-out"
          test_harness_cli_and_contracts;
      ] );
    ( "expect matchers (TF01r)",
      [ tc "Level 1 matchers and not_" test_expect_matchers ] );
    ( "self corpus (TF01r)",
      [
        tc "85-case replay, sabotage, and malformed records"
          test_self_corpus_replay_and_sabotage;
      ] );
  ]

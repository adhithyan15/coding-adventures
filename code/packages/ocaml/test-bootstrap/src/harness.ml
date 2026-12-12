(* Level 0 test runner, CLI parser, panic containment, and TAP v14 reporter
   (TF01 §5, §6, §8.3).

   ids --sort UTF-8--> shuffle SplitMix64(run_seed) --> run each:
     ctx(seed = sub_seed(run_seed, id)) -> body(ctx) -> Verdict.t
     caught exceptions become Fail("panic", "the test panicked")
   --> TAP v14 on write_out; exit 0 (all pass), 1 (fail/bail/io), 2 (usage). *)

let lane = "ocaml"
let usage_exit = 2

exception Usage_error of string

type options = { seed : int64; sabotage : bool }

let default_options = { seed = 0L; sabotage = false }
let max_u64 = Bigint.sub (Bigint.pow2 64) Bigint.one

let parse_seed_u64 raw =
  if raw = "" || not (String.for_all (fun c -> c >= '0' && c <= '9') raw) then
    raise
      (Usage_error (Printf.sprintf "--seed needs a decimal u64, got %S" raw));
  let len = String.length raw in
  let i = ref 0 in
  while !i < len && raw.[!i] = '0' do
    incr i
  done;
  let significant = if !i = len then "0" else String.sub raw !i (len - !i) in
  if String.length significant > 20 then
    raise (Usage_error (Printf.sprintf "--seed %S does not fit in a u64" raw));
  let parsed = Bigint.of_string significant in
  if Bigint.compare parsed max_u64 > 0 then
    raise (Usage_error (Printf.sprintf "--seed %S does not fit in a u64" raw));
  Bigint.to_int64_wrap parsed

let parse_args args =
  let rec go seed sabotage = function
    | [] -> { seed; sabotage }
    | "--seed" :: [] -> raise (Usage_error "--seed needs a value")
    | "--seed" :: raw :: rest -> go (parse_seed_u64 raw) sabotage rest
    | "--sabotage" :: "always-pass" :: rest -> go seed true rest
    | "--sabotage" :: _ ->
        raise (Usage_error "--sabotage needs the mode always-pass")
    | "--nocapture" :: rest -> go seed sabotage rest
    | arg :: _ -> raise (Usage_error (Printf.sprintf "unknown argument %S" arg))
  in
  go 0L false args

type ctx = { seed : int64; sabotage : bool }

let ctx_deep_equal ctx actual expected =
  if ctx.sabotage then Verdict.Pass else Verdict.deep_equal actual expected

let ctx_error_is ctx raised expected_id =
  if ctx.sabotage then Verdict.Pass else Verdict.error_is raised expected_id

type outcome = { id : string; verdict : Verdict.t }

type summary = {
  total : int;
  passed : int;
  failed : int;
  bailed : bool;
  outcomes : outcome list;
}

let exit_code s = if s.bailed || s.failed > 0 then 1 else 0

(* YAML double-quoted scalar escaping for every control, quote, backslash,
   C1/DEL, Unicode line-breaking scalar, BOM, and malformed UTF-8 byte. *)
let yaml_quote text =
  let b = Buffer.create (String.length text + 4) in
  Buffer.add_char b '"';
  let n = String.length text in
  let rec go i =
    if i < n then
      let d = String.get_utf_8_uchar text i in
      if Uchar.utf_decode_is_valid d then (
        let u = Uchar.utf_decode_uchar d in
        let c = Uchar.to_int u in
        (match c with
        | 0x22 -> Buffer.add_string b "\\\""
        | 0x5c -> Buffer.add_string b "\\\\"
        | 0x0a -> Buffer.add_string b "\\n"
        | 0x09 -> Buffer.add_string b "\\t"
        | 0x0d -> Buffer.add_string b "\\r"
        | _
          when c <= 0x1f
               || (c >= 0x7f && c <= 0x9f)
               || c = 0x2028 || c = 0x2029 || c = 0xfeff ->
            Printf.bprintf b "\\u%04x" c
        | _ -> Buffer.add_utf_8_uchar b u);
        go (i + Uchar.utf_decode_length d))
      else (
        Printf.bprintf b "\\x%02x" (Char.code text.[i]);
        go (i + 1))
  in
  go 0;
  Buffer.add_char b '"';
  Buffer.contents b

type suite = {
  mutable tests : (string * (ctx -> Verdict.t)) list;
  seen : (string, unit) Hashtbl.t;
  mutable problems : string list;
}

let create_suite () = { tests = []; seen = Hashtbl.create 32; problems = [] }

let add suite id body =
  if not (Tfv.valid_record_id id) then
    suite.problems <- Printf.sprintf "invalid test id %S" id :: suite.problems
  else if Hashtbl.mem suite.seen id then
    suite.problems <- Printf.sprintf "duplicate test id %S" id :: suite.problems
  else (
    Hashtbl.add suite.seen id ();
    suite.tests <- (id, body) :: suite.tests)

let run ?(options = default_options) ~write_out ~flush_out ?write_err suite =
  write_out "TAP version 14\n";
  write_out (Printf.sprintf "# tf-lane: %s\n" lane);
  write_out (Printf.sprintf "# tf-seed: %Lu\n" options.seed);
  if suite.problems <> [] then (
    let reason = String.concat "; " (List.rev suite.problems) in
    write_out (Printf.sprintf "Bail out! %s\n" reason);
    flush_out ();
    {
      total = List.length suite.tests;
      passed = 0;
      failed = 0;
      bailed = true;
      outcomes = [];
    })
  else
    let by_id = Hashtbl.create (max 1 (List.length suite.tests)) in
    let ids =
      List.map
        (fun (id, body) ->
          Hashtbl.add by_id id body;
          id)
        (List.rev suite.tests)
    in
    let order = Prng.shuffle_order options.seed ids in
    let total = List.length order in
    (* Write and flush the plan BEFORE executing any test body. *)
    write_out (Printf.sprintf "1..%d\n" total);
    flush_out ();
    let rec step number passed failed outcomes = function
      | [] ->
          flush_out ();
          {
            total;
            passed;
            failed;
            bailed = false;
            outcomes = List.rev outcomes;
          }
      | id :: rest -> (
          let body = Hashtbl.find by_id id in
          let ctx =
            {
              seed = Prng.sub_seed options.seed id;
              sabotage = options.sabotage;
            }
          in
          let verdict =
            match Safe.recoverable (fun () -> body ctx) with
            | Ok v -> v
            | Error exn ->
                (* Never leak the exception's payload or message into TAP. *)
                Option.iter
                  (fun err ->
                    err
                      (Printf.sprintf "panic in %s (%s)\n" id
                         (Safe.exn_name exn)))
                  write_err;
                Verdict.Fail
                  { failure_id = "panic"; message = "the test panicked" }
          in
          match verdict with
          | Verdict.Pass ->
              write_out (Printf.sprintf "ok %d - %s\n" number id);
              step (number + 1) (passed + 1) failed
                ({ id; verdict } :: outcomes)
                rest
          | Verdict.Fail { failure_id; message } ->
              (* Enforce the closed vocabulary at the TAP serialization
                 boundary so caller-constructed invalid IDs never escape. *)
              if not (Verdict.is_registered_failure_id failure_id) then (
                write_out "Bail out! invalid failure id\n";
                flush_out ();
                {
                  total;
                  passed;
                  failed;
                  bailed = true;
                  outcomes = List.rev outcomes;
                })
              else (
                write_out (Printf.sprintf "not ok %d - %s\n" number id);
                write_out "  ---\n";
                write_out
                  (Printf.sprintf "  failure_id: %s\n" (yaml_quote failure_id));
                write_out
                  (Printf.sprintf "  message: %s\n" (yaml_quote message));
                write_out "  ...\n";
                step (number + 1) passed (failed + 1)
                  ({ id; verdict } :: outcomes)
                  rest))
    in
    step 1 0 0 [] order

let run_main_with ~write_out ~flush_out ~write_err suite args =
  match parse_args args with
  | exception Usage_error msg ->
      write_err (Printf.sprintf "test-bootstrap: %s\n" msg);
      write_err "usage: <test binary> [--seed <u64>] [--sabotage always-pass]\n";
      usage_exit
  | options -> (
      try
        let summary = run ~options ~write_out ~flush_out ~write_err suite in
        exit_code summary
      with Sys_error msg ->
        (try write_err (Printf.sprintf "test-bootstrap: output error: %s\n" msg)
         with Sys_error _ -> ());
        1)

let run_main suite args =
  run_main_with
    ~write_out:(Out_channel.output_string stdout)
    ~flush_out:(fun () -> Out_channel.flush stdout)
    ~write_err:(Out_channel.output_string stderr)
    suite args

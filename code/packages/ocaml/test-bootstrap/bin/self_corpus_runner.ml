(* Standalone CLI runner for code/specs/fixtures/test-bootstrap-v1/cases.tfv
   (TF01 §4, §6; TF01r §8). *)

open Coding_adventures_test_bootstrap

let fixture_rel =
  List.fold_left Filename.concat "code"
    [ "specs"; "fixtures"; "test-bootstrap-v1"; "cases.tfv" ]

let find_corpus_from start_dir =
  let rec walk remaining dir =
    let candidate = Filename.concat dir fixture_rel in
    if Sys.file_exists candidate then Some candidate
    else if remaining <= 0 then None
    else
      let parent = Filename.dirname dir in
      if String.equal parent dir then None else walk (remaining - 1) parent
  in
  walk 16 start_dir

let locate_corpus () =
  match find_corpus_from (Sys.getcwd ()) with
  | Some _ as found -> found
  | None -> find_corpus_from (Filename.dirname Sys.executable_name)

let fail_err msg =
  Out_channel.output_string stderr (msg ^ "\n");
  Out_channel.flush stderr;
  Stdlib.exit 1

let () =
  let args = Array.to_list (Array.sub Sys.argv 1 (Array.length Sys.argv - 1)) in
  (* Parse CLI arguments first so invalid usage exits 2 with empty stdout. *)
  (match Harness.parse_args args with
  | exception Harness.Usage_error msg ->
      Out_channel.output_string stderr
        (Printf.sprintf "test-bootstrap: %s\n" msg);
      Out_channel.output_string stderr
        "usage: self_corpus_runner [--seed <u64>] [--sabotage always-pass]\n";
      Out_channel.flush stderr;
      Stdlib.exit Harness.usage_exit
  | _ -> ());
  let path =
    match locate_corpus () with
    | Some p -> p
    | None ->
        fail_err
          "test-bootstrap: could not locate \
           code/specs/fixtures/test-bootstrap-v1/cases.tfv"
  in
  let text =
    try In_channel.with_open_bin path In_channel.input_all
    with Sys_error msg ->
      fail_err
        (Printf.sprintf "test-bootstrap: failed to read %s: %s" path msg)
  in
  match Tfv.parse_file text with
  | Error msg ->
      fail_err
        (Printf.sprintf "test-bootstrap: failed to parse %s: %s" path msg)
  | Ok records ->
      let suite = Self_corpus.build_suite records in
      Stdlib.exit (Harness.run_main suite args)

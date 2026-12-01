(* Level 1 Jest/Vitest-style assertion matchers built on TF01 deep equality
   (TF01r §7). *)

exception Assertion_error of { message : string; operator : string }

type 'a expectation = { actual : 'a; is_not : bool }

let expect actual = { actual; is_not = false }
let not_ exp = { exp with is_not = not exp.is_not }

let assert_result exp ~operator ~pass ~message =
  let ok = if exp.is_not then not pass else pass in
  if not ok then
    let full_msg = if exp.is_not then "not " ^ message else message in
    raise (Assertion_error { message = full_msg; operator })

let string_contains ~haystack ~needle =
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

let to_be ?(eq = ( = )) ?(show = fun _ -> "<value>") expected exp =
  assert_result exp ~operator:"to_be"
    ~pass:(eq exp.actual expected)
    ~message:
      (Printf.sprintf "expected %s to be %s" (show exp.actual) (show expected))

let to_be_phys ?(show = fun _ -> "<value>") expected exp =
  assert_result exp ~operator:"to_be_phys"
    ~pass:(exp.actual == expected)
    ~message:
      (Printf.sprintf "expected %s to be physically equal to %s"
         (show exp.actual) (show expected))

let to_be_f64 expected exp =
  let a_bits = Tfv.f64_bits_of_float exp.actual in
  let e_bits = Tfv.f64_bits_of_float expected in
  assert_result exp ~operator:"to_be_f64"
    ~pass:(Tfv.f64_equal a_bits e_bits)
    ~message:
      (Printf.sprintf "expected %s to be %s"
         (Tfv.encode_value (Tfv.F64 a_bits))
         (Tfv.encode_value (Tfv.F64 e_bits)))

let to_equal conv expected exp =
  let a_val = conv exp.actual in
  let e_val = conv expected in
  assert_result exp ~operator:"to_equal"
    ~pass:(Tfv.values_equal a_val e_val)
    ~message:
      (Printf.sprintf "expected %s to equal %s" (Tfv.encode_value a_val)
         (Tfv.encode_value e_val))

let to_equal_tfv expected exp = to_equal Fun.id expected exp

let to_strict_equal ?(extra_check = fun _ _ -> true) conv expected exp =
  let a_val = conv exp.actual in
  let e_val = conv expected in
  let pass = Tfv.values_equal a_val e_val && extra_check exp.actual expected in
  assert_result exp ~operator:"to_strict_equal" ~pass
    ~message:
      (Printf.sprintf "expected %s to strictly equal %s"
         (Tfv.encode_value a_val) (Tfv.encode_value e_val))

let check_bool ~operator ~expected_bool exp =
  assert_result exp ~operator
    ~pass:(exp.actual = expected_bool)
    ~message:(Printf.sprintf "expected %b to be %b" exp.actual expected_bool)

let to_be_true exp = check_bool ~operator:"to_be_true" ~expected_bool:true exp
let to_be_false exp = check_bool ~operator:"to_be_false" ~expected_bool:false exp
let to_be_truthy exp = check_bool ~operator:"to_be_truthy" ~expected_bool:true exp
let to_be_falsy exp = check_bool ~operator:"to_be_falsy" ~expected_bool:false exp

let to_be_none exp =
  assert_result exp ~operator:"to_be_none"
    ~pass:(Option.is_none exp.actual)
    ~message:"expected option to be None"

let to_be_null exp = to_be_none exp

let to_be_some exp =
  assert_result exp ~operator:"to_be_some"
    ~pass:(Option.is_some exp.actual)
    ~message:"expected option to be Some"

let to_be_ok exp =
  assert_result exp ~operator:"to_be_ok"
    ~pass:(Result.is_ok exp.actual)
    ~message:"expected result to be Ok"

let to_be_error exp =
  assert_result exp ~operator:"to_be_error"
    ~pass:(Result.is_error exp.actual)
    ~message:"expected result to be Error"

let to_be_nan exp =
  assert_result exp ~operator:"to_be_nan"
    ~pass:(Float.is_nan exp.actual)
    ~message:(Printf.sprintf "expected %g to be NaN" exp.actual)

let to_be_close_to ?(precision = 2) expected exp =
  if precision < 0 || precision > 15 then
    raise (Error.Argument_error "precision must be in [0, 15]");
  let tol = (10.0 ** float_of_int (-precision)) /. 2.0 in
  let pass =
    (not (Float.is_nan exp.actual))
    && (not (Float.is_nan expected))
    && abs_float (exp.actual -. expected) < tol
  in
  assert_result exp ~operator:"to_be_close_to" ~pass
    ~message:
      (Printf.sprintf "expected %g to be close to %g within tolerance %g"
         exp.actual expected tol)

let check_order ~operator ~op_sym ~pred ~cmp ~show expected exp =
  let c = cmp exp.actual expected in
  assert_result exp ~operator ~pass:(pred c)
    ~message:
      (Printf.sprintf "expected %s %s %s" (show exp.actual) op_sym
         (show expected))

let to_be_greater_than ?(cmp = Stdlib.compare) ?(show = fun _ -> "<value>")
    expected exp =
  check_order ~operator:"to_be_greater_than" ~op_sym:">"
    ~pred:(fun c -> c > 0)
    ~cmp ~show expected exp

let to_be_greater_than_or_equal ?(cmp = Stdlib.compare)
    ?(show = fun _ -> "<value>") expected exp =
  check_order ~operator:"to_be_greater_than_or_equal" ~op_sym:">="
    ~pred:(fun c -> c >= 0)
    ~cmp ~show expected exp

let to_be_less_than ?(cmp = Stdlib.compare) ?(show = fun _ -> "<value>")
    expected exp =
  check_order ~operator:"to_be_less_than" ~op_sym:"<"
    ~pred:(fun c -> c < 0)
    ~cmp ~show expected exp

let to_be_less_than_or_equal ?(cmp = Stdlib.compare)
    ?(show = fun _ -> "<value>") expected exp =
  check_order ~operator:"to_be_less_than_or_equal" ~op_sym:"<="
    ~pred:(fun c -> c <= 0)
    ~cmp ~show expected exp

let check_f64_order ~operator ~op_sym ~pred expected exp =
  let pass =
    (not (Float.is_nan exp.actual))
    && (not (Float.is_nan expected))
    && pred exp.actual expected
  in
  assert_result exp ~operator ~pass
    ~message:(Printf.sprintf "expected %g %s %g" exp.actual op_sym expected)

let to_be_greater_than_f64 expected exp =
  check_f64_order ~operator:"to_be_greater_than_f64" ~op_sym:">" ~pred:( > )
    expected exp

let to_be_greater_than_or_equal_f64 expected exp =
  check_f64_order ~operator:"to_be_greater_than_or_equal_f64" ~op_sym:">="
    ~pred:( >= ) expected exp

let to_be_less_than_f64 expected exp =
  check_f64_order ~operator:"to_be_less_than_f64" ~op_sym:"<" ~pred:( < )
    expected exp

let to_be_less_than_or_equal_f64 expected exp =
  check_f64_order ~operator:"to_be_less_than_or_equal_f64" ~op_sym:"<="
    ~pred:( <= ) expected exp

let to_contain_substring needle exp =
  assert_result exp ~operator:"to_contain_substring"
    ~pass:(string_contains ~haystack:exp.actual ~needle)
    ~message:(Printf.sprintf "expected %S to contain %S" exp.actual needle)

let to_contain ?(eq = ( = )) item exp =
  assert_result exp ~operator:"to_contain"
    ~pass:(List.exists (eq item) exp.actual)
    ~message:"expected list to contain item"

let to_contain_tfv item exp = to_contain ~eq:Tfv.values_equal item exp

let to_have_length len_fn expected_len exp =
  let actual_len = len_fn exp.actual in
  assert_result exp ~operator:"to_have_length"
    ~pass:(actual_len = expected_len)
    ~message:
      (Printf.sprintf "expected length %d, got %d" expected_len actual_len)

let to_have_string_length expected_len exp =
  to_have_length String.length expected_len exp

let to_have_list_length expected_len exp =
  to_have_length List.length expected_len exp

let to_throw ?substring exp =
  let pass, message =
    match Safe.recoverable exp.actual with
    | Ok _ -> (false, "expected function to throw")
    | Error exn -> (
        let text = Printexc.to_string exn in
        match substring with
        | None -> (true, Printf.sprintf "threw %s" text)
        | Some sub ->
            ( string_contains ~haystack:text ~needle:sub,
              Printf.sprintf "expected thrown %S to contain %S" text sub ))
  in
  assert_result exp ~operator:"to_throw" ~pass ~message

let to_throw_matching pred exp =
  let pass, message =
    match Safe.recoverable exp.actual with
    | Ok _ -> (false, "expected function to throw")
    | Error exn ->
        ( pred exn,
          Printf.sprintf "thrown exception %s did not match predicate"
            (Safe.exn_name exn) )
  in
  assert_result exp ~operator:"to_throw_matching" ~pass ~message

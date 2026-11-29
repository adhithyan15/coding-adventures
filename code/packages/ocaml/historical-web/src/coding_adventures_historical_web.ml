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

type document = {
  nodes : node array;
  attributes : attribute array;
  root_count : int;
  first_root : int;
}

let node_at d i =
  if i < 0 || i >= Array.length d.nodes then None else Some d.nodes.(i)

let attribute_at d i =
  if i < 0 || i >= Array.length d.attributes then None
  else Some d.attributes.(i)

let root_count d = d.root_count
let first_root d = d.first_root
let node_count d = Array.length d.nodes
let attribute_count d = Array.length d.attributes
let error kind offset = Error { kind; offset }

let encode_http09_request address =
  let n = String.length address in
  if n = 0 then error Invalid_address None
  else
    let rec check i =
      if i = n then Ok ("GET " ^ address ^ "\r\n")
      else
        let c = Char.code address.[i] in
        if c < 0x21 || c > 0x7e then error Invalid_address (Some i)
        else check (i + 1)
    in
    check 0

let parse_http09_request wire =
  let n = String.length wire in
  let prefix = "GET " in
  let rec check_prefix i =
    if i = min n 4 then
      if n < 4 then error Invalid_request (Some n)
      else if wire.[n - 1] <> '\n' then error Invalid_request (Some n)
      else
        let ending = if n >= 2 && wire.[n - 2] = '\r' then 2 else 1 in
        let finish = n - ending in
        if finish <= 4 then error Invalid_request (Some 4)
        else
          let rec check_address j =
            if j = finish then Ok (String.sub wire 4 (finish - 4))
            else
              let c = Char.code wire.[j] in
              if c < 0x21 || c > 0x7e then error Invalid_request (Some j)
              else check_address (j + 1)
          in
          check_address 4
    else if wire.[i] <> prefix.[i] then error Invalid_request (Some i)
    else check_prefix (i + 1)
  in
  check_prefix 0

let decode_http09_response body =
  let rec check i =
    if i = String.length body then Ok (String.sub body 0 (String.length body))
    else if Char.code body.[i] > 0x7f then error Invalid_response (Some i)
    else check (i + 1)
  in
  check 0

(* Validate UTF-8 by byte, so the reported location is the first byte of the
   malformed sequence. This also rejects overlong forms and UTF-16 surrogates. *)
let invalid_utf8_offset s =
  let n = String.length s in
  let byte i = Char.code s.[i] in
  let continuation b = b land 0xc0 = 0x80 in
  let rec loop i =
    if i = n then None
    else
      let a = byte i in
      let width, second_min, second_max =
        if a <= 0x7f then (1, 0x80, 0xbf)
        else if a >= 0xc2 && a <= 0xdf then (2, 0x80, 0xbf)
        else if a = 0xe0 then (3, 0xa0, 0xbf)
        else if a >= 0xe1 && a <= 0xec then (3, 0x80, 0xbf)
        else if a = 0xed then (3, 0x80, 0x9f)
        else if a >= 0xee && a <= 0xef then (3, 0x80, 0xbf)
        else if a = 0xf0 then (4, 0x90, 0xbf)
        else if a >= 0xf1 && a <= 0xf3 then (4, 0x80, 0xbf)
        else if a = 0xf4 then (4, 0x80, 0x8f)
        else (0, 0, 0)
      in
      if width = 0 then Some i
      else if width = 1 then loop (i + 1)
      else if i + width > n then Some i
      else if byte (i + 1) < second_min || byte (i + 1) > second_max then Some i
      else
        let rec rest j =
          if j = width then loop (i + width)
          else if continuation (byte (i + j)) then rest (j + 1)
          else Some i
        in
        rest 2
  in
  loop 0

let is_space = function ' ' | '\t' | '\n' | '\r' | '\012' -> true | _ -> false
let is_letter c = (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z')
let is_name c = is_letter c || (c >= '0' && c <= '9') || c = '-'

let lower_ascii c =
  if c >= 'A' && c <= 'Z' then Char.chr (Char.code c + 32) else c

let lower_string s = String.map lower_ascii s

let decode_entities s =
  let n = String.length s in
  let out = Buffer.create n in
  let rec loop i =
    if i >= n then Buffer.contents out
    else if i + 4 <= n && String.sub s i 4 = "&lt;" then (
      Buffer.add_char out '<';
      loop (i + 4))
    else if i + 4 <= n && String.sub s i 4 = "&gt;" then (
      Buffer.add_char out '>';
      loop (i + 4))
    else if i + 5 <= n && String.sub s i 5 = "&amp;" then (
      Buffer.add_char out '&';
      loop (i + 5))
    else (
      Buffer.add_char out s.[i];
      loop (i + 1))
  in
  loop 0

type token = {
  closing : bool;
  name : string;
  raw_start : int;
  raw_end : int;
  finish : int;
}

type frame = { tag : string; index : int }

type mutable_node = {
  kind : node_kind;
  parent_index : int;
  mutable first_child_index : int;
  mutable next_sibling_index : int;
  tag : string option;
  text : string option;
  first_attribute_index : int;
  attribute_count : int;
}

type 'a vector = { mutable data : 'a option array; mutable length : int }

let vector () = { data = Array.make 16 None; length = 0 }

let push v x =
  if v.length = Array.length v.data then (
    let next = Array.make (max 1 (2 * v.length)) None in
    Array.blit v.data 0 next 0 v.length;
    v.data <- next);
  v.data.(v.length) <- Some x;
  v.length <- v.length + 1

let get v i = match v.data.(i) with Some x -> x | None -> assert false
let freeze v f = Array.init v.length (fun i -> f (get v i))

type builder = {
  source : string;
  length : int;
  nodes : mutable_node vector;
  attrs : attribute vector;
  mutable stack : frame list;
  mutable stack_depth : int;
  scopes : (string, int list) Hashtbl.t;
  last_child : (int, int) Hashtbl.t;
  mutable root_count : int;
  mutable first_root : int;
  mutable last_root : int;
  pending : Buffer.t;
  mutable pending_parent : int;
}

let slice b a z =
  if z <= a then "" else String.sub b.source a (min b.length z - a)

let has_at b i s =
  i >= 0
  && i + String.length s <= b.length
  && String.sub b.source i (String.length s) = s

let parent b = match b.stack with [] -> -1 | f :: _ -> f.index

let flush b =
  if Buffer.length b.pending > 0 then (
    let value = Buffer.contents b.pending in
    Buffer.clear b.pending;
    b.pending_parent <- -2;
    let _ =
      let i = b.nodes.length and p = parent b in
      let nd : mutable_node =
        {
          kind = Text;
          parent_index = p;
          first_child_index = -1;
          next_sibling_index = -1;
          tag = None;
          text = Some value;
          first_attribute_index = -1;
          attribute_count = 0;
        }
      in
      push b.nodes nd;
      if p < 0 then (
        (if b.root_count = 0 then (
           b.first_root <- i;
           b.last_root <- i)
         else
           let prev = get b.nodes b.last_root in
           prev.next_sibling_index <- i;
           b.last_root <- i);
        b.root_count <- b.root_count + 1)
      else if Hashtbl.mem b.last_child p then (
        let previous = Hashtbl.find b.last_child p in
        (get b.nodes previous).next_sibling_index <- i;
        Hashtbl.replace b.last_child p i)
      else (
        (get b.nodes p).first_child_index <- i;
        Hashtbl.add b.last_child p i);
      i
    in
    ignore b)

let add_text b text =
  if text <> "" then
    let p = parent b in
    if Buffer.length b.pending = 0 || b.pending_parent = p then (
      if Buffer.length b.pending = 0 then b.pending_parent <- p;
      Buffer.add_string b.pending text)
    else (
      flush b;
      b.pending_parent <- p;
      Buffer.add_string b.pending text)

let add_element b tag attributes =
  let index = b.nodes.length and p = parent b in
  let attr_start = if attributes = [] then -1 else b.attrs.length in
  List.iter (push b.attrs) attributes;
  let nd : mutable_node =
    {
      kind = Element;
      parent_index = p;
      first_child_index = -1;
      next_sibling_index = -1;
      tag = Some tag;
      text = None;
      first_attribute_index = attr_start;
      attribute_count = List.length attributes;
    }
  in
  push b.nodes nd;
  if p < 0 then (
    if b.root_count = 0 then (
      b.first_root <- index;
      b.last_root <- index)
    else (get b.nodes b.last_root).next_sibling_index <- index;
    b.root_count <- b.root_count + 1;
    b.last_root <- index)
  else if Hashtbl.mem b.last_child p then (
    let previous = Hashtbl.find b.last_child p in
    (get b.nodes previous).next_sibling_index <- index;
    Hashtbl.replace b.last_child p index)
  else (
    (get b.nodes p).first_child_index <- index;
    Hashtbl.add b.last_child p index);
  if tag <> "p" && tag <> "isindex" then (
    let depth = b.stack_depth in
    b.stack <- { tag; index } :: b.stack;
    b.stack_depth <- b.stack_depth + 1;
    let old = try Hashtbl.find b.scopes tag with Not_found -> [] in
    Hashtbl.replace b.scopes tag (depth :: old));
  index

let close_to b depth =
  while b.stack_depth > depth do
    match b.stack with
    | [] -> ()
    | f :: rest -> (
        b.stack <- rest;
        b.stack_depth <- b.stack_depth - 1;
        match Hashtbl.find_opt b.scopes f.tag with
        | Some (_ :: tail) ->
            if tail = [] then Hashtbl.remove b.scopes f.tag
            else Hashtbl.replace b.scopes f.tag tail
        | _ -> ())
  done

let latest b tags boundaries =
  let depth names =
    List.fold_left
      (fun best name ->
        match Hashtbl.find_opt b.scopes name with
        | Some (d :: _) -> max best d
        | _ -> best)
      (-1) names
  in
  let found = depth tags and boundary = depth boundaries in
  if found > boundary then Some found else None

let parse_tag b start =
  let closing = has_at b start "</" in
  let name_start = start + if closing then 2 else 1 in
  if name_start >= b.length || not (is_letter b.source.[name_start]) then None
  else
    let rec name_end i =
      if i < b.length && is_name b.source.[i] then name_end (i + 1) else i
    in
    let stop = name_end (name_start + 1) in
    let name = lower_string (slice b name_start stop) in
    if stop < b.length && b.source.[stop] = '>' then
      Some
        { closing; name; raw_start = stop; raw_end = stop; finish = stop + 1 }
    else if stop >= b.length || not (is_space b.source.[stop]) then None
    else
      let rec seek i quote =
        if i >= b.length then None
        else
          let c = b.source.[i] in
          match quote with
          | Some q ->
              if c = '<' then None
              else seek (i + 1) (if c = q then None else quote)
          | None ->
              if c = '>' then
                Some
                  {
                    closing;
                    name;
                    raw_start = stop;
                    raw_end = i;
                    finish = i + 1;
                  }
              else if c = '<' then None
              else if c = '\'' || c = '"' then seek (i + 1) (Some c)
              else seek (i + 1) None
      in
      seek stop None

let parse_attributes b start stop =
  let i = ref start
  and result = ref []
  and seen = Hashtbl.create 3
  and valid = ref true in
  let skip p =
    while !p < stop && is_space b.source.[!p] do
      incr p
    done
  in
  while !valid && !i < stop do
    let before = !i in
    skip i;
    if !i = before || !i >= stop || not (is_letter b.source.[!i]) then
      valid := false
    else
      let begin_name = !i in
      incr i;
      while !i < stop && is_name b.source.[!i] do
        incr i
      done;
      let name = lower_string (slice b begin_name !i) and name_end = !i in
      let probe = ref !i in
      skip probe;
      let value =
        if !probe < stop && b.source.[!probe] = '=' then (
          incr probe;
          skip probe;
          if
            !probe < stop
            && (b.source.[!probe] = '\'' || b.source.[!probe] = '"')
          then (
            let q = b.source.[!probe] in
            incr probe;
            let vstart = !probe in
            while
              !probe < stop
              && b.source.[!probe] <> q
              && b.source.[!probe] <> '<'
            do
              incr probe
            done;
            if !probe >= stop || b.source.[!probe] <> q then (
              valid := false;
              None)
            else
              let v = decode_entities (slice b vstart !probe) in
              i := !probe + 1;
              Some v)
          else
            let vstart = !probe in
            while
              !probe < stop
              && (not (is_space b.source.[!probe]))
              && not (List.mem b.source.[!probe] [ '\''; '"'; '='; '<'; '>' ])
            do
              incr probe
            done;
            if !probe = vstart then (
              i := name_end;
              None)
            else
              let v = decode_entities (slice b vstart !probe) in
              i := !probe;
              Some v)
        else (
          i := name_end;
          None)
      in
      if
        !valid
        && List.mem name [ "name"; "href"; "type" ]
        && not (Hashtbl.mem seen name)
      then (
        Hashtbl.add seen name ();
        result := { name; value } :: !result)
  done;
  List.rev !result

let known_tags =
  [
    "title";
    "address";
    "a";
    "h1";
    "h2";
    "h3";
    "h4";
    "h5";
    "h6";
    "ul";
    "menu";
    "dir";
    "li";
    "dl";
    "dt";
    "dd";
    "p";
    "isindex";
    "xmp";
    "listing";
    "plaintext";
  ]

let raw_scan b name position =
  let needle = "</" ^ name ^ ">" in
  let i = ref position in
  while
    !i + String.length needle <= b.length
    && String.lowercase_ascii (slice b !i (!i + String.length needle)) <> needle
  do
    incr i
  done;
  if !i + String.length needle > b.length then (
    add_text b (slice b position b.length);
    b.length)
  else (
    add_text b (slice b position !i);
    flush b;
    close_to b (b.stack_depth - 1);
    !i + String.length needle)

let parse_html_valid input =
  let n = String.length input
  and normalized = Buffer.create (String.length input) in
  let rec normalize i =
    if i < n then
      if input.[i] = '\r' && i + 1 < n && input.[i + 1] = '\n' then (
        Buffer.add_char normalized '\n';
        normalize (i + 2))
      else (
        Buffer.add_char normalized input.[i];
        normalize (i + 1))
  in
  normalize 0;
  let source = Buffer.contents normalized in
  let b =
    {
      source;
      length = String.length source;
      nodes = vector ();
      attrs = vector ();
      stack = [];
      stack_depth = 0;
      scopes = Hashtbl.create 16;
      last_child = Hashtbl.create 16;
      root_count = 0;
      first_root = -1;
      last_root = -1;
      pending = Buffer.create 64;
      pending_parent = -2;
    }
  in
  let position = ref 0 in
  let continue = ref true in
  while !position < b.length && !continue do
    let next = ref !position in
    while !next < b.length && b.source.[!next] <> '<' do
      incr next
    done;
    add_text b (decode_entities (slice b !position !next));
    position := !next;
    if !position < b.length then
      if has_at b !position "<!--" then (
        let end_pos = ref (!position + 4) in
        while !end_pos + 3 <= b.length && not (has_at b !end_pos "-->") do
          incr end_pos
        done;
        position := if !end_pos + 3 <= b.length then !end_pos + 3 else b.length)
      else
        match parse_tag b !position with
        | None ->
            add_text b "<";
            incr position
        | Some token ->
            position := token.finish;
            if
              (not (List.mem token.name known_tags))
              || (token.closing && List.mem token.name [ "p"; "isindex" ])
            then ()
            else
              let target =
                if token.closing then latest b [ token.name ] []
                else if token.name = "li" then
                  latest b [ "li" ] [ "ul"; "menu"; "dir" ]
                else if token.name = "dt" || token.name = "dd" then
                  latest b [ "dt"; "dd" ] [ "dl" ]
                else if
                  List.mem token.name [ "h1"; "h2"; "h3"; "h4"; "h5"; "h6" ]
                then latest b [ "h1"; "h2"; "h3"; "h4"; "h5"; "h6" ] []
                else None
              in
              if token.closing && target = None then ()
              else (
                flush b;
                Option.iter (close_to b) target;
                if token.closing then ()
                else
                  let attrs =
                    if token.name = "a" then
                      parse_attributes b token.raw_start token.raw_end
                    else []
                  in
                  ignore (add_element b token.name attrs);
                  if token.name = "plaintext" then (
                    add_text b (slice b !position b.length);
                    position := b.length;
                    continue := false)
                  else if token.name = "xmp" || token.name = "listing" then
                    position := raw_scan b token.name !position;
                  ())
  done;
  flush b;
  close_to b 0;
  let nodes =
    freeze b.nodes (fun (n : mutable_node) ->
        ({
           kind = n.kind;
           parent_index = n.parent_index;
           first_child_index = n.first_child_index;
           next_sibling_index = n.next_sibling_index;
           tag = n.tag;
           text = n.text;
           first_attribute_index = n.first_attribute_index;
           attribute_count = n.attribute_count;
         }
          : node))
  in
  Ok
    {
      nodes;
      attributes = freeze b.attrs Fun.id;
      root_count = b.root_count;
      first_root = b.first_root;
    }

let parse_html_tags1992 input =
  match invalid_utf8_offset input with
  | Some offset -> error Invalid_unicode (Some offset)
  | None -> parse_html_valid input

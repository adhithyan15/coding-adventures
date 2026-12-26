//! The library functions, one match arm per row of the shim table.
//!
//! There is no default arm: a row the loader refuses (not modelled, or
//! `apply`, which the interpreter handles itself) stops as `Unmodelled`.

use super::{unmodelled, Fault, LimitKind, Machine, Resource, Stop};
use crate::shims::{Shim, SHIMS};
use crate::term::Term;

fn badarg<T>() -> Result<T, Stop> {
    Err(Stop::Fault(Fault::Badarg))
}

fn badarith<T>() -> Result<T, Stop> {
    Err(Stop::Fault(Fault::Badarith))
}

fn function_clause<T>() -> Result<T, Stop> {
    Err(Stop::Fault(Fault::FunctionClause))
}

/// An integer result, or `Unmodelled`: Erlang would make a bignum we do not.
fn narrow(v: Option<i128>) -> Result<Term, Stop> {
    match v {
        Some(v) => Ok(Term::Int(v)),
        None => unmodelled("an integer beyond 128 bits"),
    }
}

/// A float result; Erlang has no infinities or NaN.
fn finite(v: f64) -> Result<Term, Stop> {
    if v.is_finite() {
        Ok(Term::Float(v))
    } else {
        badarith()
    }
}

fn as_float(t: Term) -> Result<f64, Stop> {
    match t {
        Term::Int(i) => Ok(i as f64),
        Term::Float(f) => Ok(f),
        _ => badarith(),
    }
}

fn int(t: Term) -> Result<i128, Stop> {
    match t {
        Term::Int(i) => Ok(i),
        _ => badarith(),
    }
}

/// `erlang:trunc/floor`: a float to an integer; integers pass through.
fn whole(t: Term, round: fn(f64) -> f64) -> Result<Term, Stop> {
    match t {
        Term::Int(i) => Ok(Term::Int(i)),
        Term::Float(f) => {
            // 2^127 is the first float an i128 cannot hold.
            let r = round(f);
            if r.abs() < 170_141_183_460_469_231_731_687_303_715_884_105_728.0 {
                Ok(Term::Int(r as i128))
            } else {
                unmodelled("an integer beyond 128 bits")
            }
        }
        _ => badarg(),
    }
}

/// `a bsl n`, where a negative `n` shifts right.
fn shift(a: i128, n: i128) -> Result<Term, Stop> {
    if n <= 0 {
        // Past the width, an arithmetic shift leaves the sign.
        let by = n.unsigned_abs().min(127) as u32;
        return Ok(Term::Int(a >> by));
    }
    if a == 0 {
        return Ok(Term::Int(0));
    }
    let fits = u32::try_from(n).ok().filter(|&n| n < 128).and_then(|n| {
        let v = a << n;
        (v >> n == a).then_some(v)
    });
    narrow(fits)
}

impl Machine<'_, '_> {
    /// The elements of a proper list, charging a step for each.
    pub(super) fn proper_list(&mut self, mut t: Term) -> Result<Vec<Term>, Stop> {
        let mut items = Vec::new();
        loop {
            match t {
                Term::Nil => return Ok(items),
                Term::Cons(i) => {
                    self.tick()?;
                    let (head, tail) = self.heap.conses[i as usize];
                    self.charge(std::mem::size_of::<Term>())?;
                    items.push(head);
                    t = tail;
                }
                _ => return badarg(),
            }
        }
    }

    /// The bytes of a flat latin1 list.
    fn bytes(&mut self, t: Term) -> Result<Vec<u8>, Stop> {
        let items = self.proper_list(t)?;
        items
            .iter()
            .map(|&i| match i {
                Term::Int(v) => match u8::try_from(v) {
                    Ok(b) => Ok(b),
                    Err(_) if v > 255 => unmodelled("a code point above 255 on a latin1 device"),
                    Err(_) => badarg(),
                },
                // Real `erl` accepts nested lists and binaries here too.
                _ => unmodelled("a deep character list"),
            })
            .collect()
    }

    fn byte_list(&mut self, bytes: &[u8]) -> Result<Term, Stop> {
        let items: Vec<Term> = bytes.iter().map(|&b| Term::Int(i128::from(b))).collect();
        self.list(&items, Term::Nil)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), Stop> {
        // Output is bounded by the step budget, one step per byte.
        self.steps_left =
            self.steps_left.checked_sub(bytes.len() as u64).ok_or(Stop::Limit(LimitKind::Steps))?;
        self.host.stdout.write_all(bytes).map_err(|_| Stop::Fault(Fault::Io))
    }

    fn read(&mut self) -> Result<Option<u8>, Stop> {
        self.tick()?;
        self.host.stdin.read_byte().map_err(|_| Stop::Fault(Fault::Io))
    }

    fn atomics(&mut self, reference: Term, index: Term) -> Result<(usize, usize), Stop> {
        let (Term::Ref(r), Term::Int(i)) = (reference, index) else { return badarg() };
        match &self.resources[r as usize] {
            Resource::Atomics(cells) if i >= 1 && i <= cells.len() as i128 => Ok((r as usize, i as usize - 1)),
            _ => badarg(),
        }
    }

    fn table(&mut self, reference: Term) -> Result<usize, Stop> {
        match reference {
            Term::Ref(r) if matches!(self.resources[r as usize], Resource::Ets(_)) => Ok(r as usize),
            _ => badarg(),
        }
    }

    fn resource(&mut self, resource: Resource) -> Result<Term, Stop> {
        self.charge(64)?;
        let i = u32::try_from(self.resources.len()).map_err(|_| Stop::Limit(LimitKind::Memory))?;
        self.resources.push(resource);
        Ok(Term::Ref(i))
    }

    /// The text of an atom argument.
    fn atom_text(&self, t: Term) -> Result<&str, Stop> {
        match t {
            Term::Atom(a) => Ok(&self.module.atoms.text[a as usize]),
            _ => badarg(),
        }
    }

    /// `lists:sublist(List, Start, Len)`, walking as OTP 27's `lists.erl` does.
    /// It is lazy: it looks only at the cells it needs, so what is wrong
    /// further down (an improper tail) goes unnoticed.
    ///
    /// ```text
    ///   Start = 1, list, Len >= 0   -> take Len, stopping early at []
    ///   Start >= 2, []              -> []              (Len is not looked at)
    ///   Start >= 2, [_ | T]         -> sublist(T, Start - 1, Len)
    ///   anything else               -> function_clause
    /// ```
    fn sublist(&mut self, list: Term, start: Term, len: Term) -> Result<Term, Stop> {
        let Term::Int(mut start) = start else { return function_clause() };
        let mut t = list;
        loop {
            match (t, start) {
                (Term::Nil | Term::Cons(_), 1) if matches!(len, Term::Int(n) if n >= 0) => break,
                (Term::Nil, 2..) => return Ok(Term::Nil),
                (Term::Cons(i), 2..) => {
                    self.tick()?;
                    t = self.heap.conses[i as usize].1;
                    start -= 1;
                }
                _ => return function_clause(),
            }
        }
        let Term::Int(mut left) = len else { return function_clause() };
        let mut items = Vec::new();
        while left > 0 {
            match t {
                Term::Cons(i) => {
                    self.tick()?;
                    let (head, tail) = self.heap.conses[i as usize];
                    self.charge(std::mem::size_of::<Term>())?;
                    items.push(head);
                    t = tail;
                    left -= 1;
                }
                Term::Nil => break,
                _ => return function_clause(),
            }
        }
        self.list(&items, Term::Nil)
    }

    pub(super) fn shim(&mut self, import: u32, args: &[Term]) -> Result<Term, Stop> {
        let row = self.module.imports[import as usize];
        self.ran_shims[row] = true;
        let id = Shim::of(row);
        let a = args.first().copied().unwrap_or(Term::Nil);
        let b = args.get(1).copied().unwrap_or(Term::Nil);
        let c = args.get(2).copied().unwrap_or(Term::Nil);
        let d = args.get(3).copied().unwrap_or(Term::Nil);
        match id {
            Shim::Add | Shim::Sub | Shim::Mul => match (a, b) {
                (Term::Int(x), Term::Int(y)) => narrow(match id {
                    Shim::Add => x.checked_add(y),
                    Shim::Sub => x.checked_sub(y),
                    _ => x.checked_mul(y),
                }),
                _ => {
                    let (x, y) = (as_float(a)?, as_float(b)?);
                    finite(match id {
                        Shim::Add => x + y,
                        Shim::Sub => x - y,
                        _ => x * y,
                    })
                }
            },
            Shim::FDiv => {
                let (x, y) = (as_float(a)?, as_float(b)?);
                finite(x / y)
            }
            Shim::Div | Shim::Rem => {
                let (x, y) = (int(a)?, int(b)?);
                if y == 0 {
                    return badarith();
                }
                narrow(if id == Shim::Div { x.checked_div(y) } else { x.checked_rem(y) })
            }
            Shim::Neg => match a {
                Term::Int(x) => narrow(x.checked_neg()),
                Term::Float(x) => Ok(Term::Float(-x)),
                _ => badarith(),
            },
            Shim::Band => Ok(Term::Int(int(a)? & int(b)?)),
            Shim::Bor => Ok(Term::Int(int(a)? | int(b)?)),
            Shim::Bxor => Ok(Term::Int(int(a)? ^ int(b)?)),
            Shim::Bnot => Ok(Term::Int(!int(a)?)),
            Shim::Bsl => shift(int(a)?, int(b)?),
            Shim::Bsr => {
                let by = int(b)?;
                shift(int(a)?, by.checked_neg().unwrap_or(i128::MAX))
            }
            Shim::Float => match a {
                Term::Int(x) => Ok(Term::Float(x as f64)),
                Term::Float(x) => Ok(Term::Float(x)),
                _ => badarg(),
            },
            Shim::Trunc => whole(a, f64::trunc),
            Shim::Floor => whole(a, f64::floor),
            Shim::Sqrt => {
                let x = as_float(a).or_else(|_| badarg())?;
                finite(x.sqrt())
            }
            Shim::Length => {
                let n = self.proper_list(a)?.len();
                Ok(Term::Int(n as i128))
            }
            Shim::Hd => match a {
                Term::Cons(i) => Ok(self.heap.conses[i as usize].0),
                _ => badarg(),
            },
            Shim::Get => {
                let Term::Atom(key) = a else { return unmodelled("a dictionary key that is not an atom") };
                match self.dictionary.get(&key) {
                    Some(&v) => Ok(v),
                    None => self.atom("undefined"),
                }
            }
            Shim::Put => {
                let Term::Atom(key) = a else { return unmodelled("a dictionary key that is not an atom") };
                self.charge(64)?;
                match self.dictionary.insert(key, b) {
                    Some(old) => Ok(old),
                    None => self.atom("undefined"),
                }
            }
            Shim::Error => match a {
                Term::Atom(k) => Err(Stop::Raised(self.module.atoms.text[k as usize].clone())),
                _ => unmodelled("erlang:error of a term that is not an atom"),
            },
            Shim::Display => {
                let Term::Int(v) = a else { return unmodelled("display of a term that is not an integer") };
                self.write(format!("{v}\n").as_bytes())?;
                self.atom("true")
            }
            Shim::PutChars => {
                let bytes = self.bytes(a)?;
                self.write(&bytes)?;
                self.atom("ok")
            }
            Shim::Format => {
                let format = self.bytes(a)?;
                let values = self.proper_list(b)?;
                let newline = match format.as_slice() {
                    b"~w" => "",
                    b"~w~n" => "\n",
                    _ => return unmodelled("that io:format string"),
                };
                let [Term::Int(v)] = values[..] else { return unmodelled("~w of something but one integer") };
                self.write(format!("{v}{newline}").as_bytes())?;
                self.atom("ok")
            }
            Shim::GetLine => {
                if !self.atom_text(a)?.is_empty() {
                    return unmodelled("an input prompt");
                }
                let mut line = Vec::new();
                while let Some(byte) = self.read()? {
                    line.push(byte);
                    if byte == b'\n' {
                        break;
                    }
                }
                if line.is_empty() {
                    self.atom("eof")
                } else {
                    self.byte_list(&line)
                }
            }
            Shim::GetChars => {
                if !self.atom_text(a)?.is_empty() || b != Term::Int(1) {
                    return unmodelled("io:get_chars but one byte without a prompt");
                }
                match self.read()? {
                    Some(byte) => self.byte_list(&[byte]),
                    None => self.atom("eof"),
                }
            }
            Shim::ToInteger => {
                let text = self.bytes(a)?;
                let signed = usize::from(matches!(text.first(), Some(b'+' | b'-')));
                let end = signed + text[signed..].iter().take_while(|b| b.is_ascii_digit()).count();
                if end == signed {
                    let (error, why) = (self.atom("error")?, self.atom("no_integer")?);
                    return self.tuple(vec![error, why]);
                }
                let Some(value) = std::str::from_utf8(&text[..end]).ok().and_then(|s| s.parse::<i128>().ok())
                else {
                    return unmodelled("an integer beyond 128 bits");
                };
                let rest = self.byte_list(&text[end..])?;
                self.tuple(vec![Term::Int(value), rest])
            }
            Shim::ListToInteger => {
                let text = self.bytes(a)?;
                let digits = text.strip_prefix(b"-").or_else(|| text.strip_prefix(b"+")).unwrap_or(&text);
                if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
                    return badarg();
                }
                match std::str::from_utf8(&text).ok().and_then(|s| s.parse::<i128>().ok()) {
                    Some(v) => Ok(Term::Int(v)),
                    None => unmodelled("an integer beyond 128 bits"),
                }
            }
            Shim::Trim => {
                let text = self.bytes(a)?;
                let [drop] = self.bytes(c)?[..] else { return unmodelled("string:trim of several characters") };
                if drop == b'\r' {
                    return unmodelled("string:trim of a carriage return");
                }
                let kept = match self.atom_text(b)? {
                    "leading" => &text[text.iter().take_while(|&&x| x == drop).count()..],
                    "trailing" => &text[..text.len() - text.iter().rev().take_while(|&&x| x == drop).count()],
                    _ => return unmodelled("that string:trim direction"),
                };
                let kept = kept.to_vec();
                self.byte_list(&kept)
            }
            Shim::Split => {
                let text = self.bytes(a)?;
                let [separator] = self.bytes(b)?[..] else { return unmodelled("a long string:split separator") };
                if separator == b'\r' {
                    return unmodelled("string:split at a carriage return");
                }
                let parts: Vec<Term> = match text.iter().position(|&x| x == separator) {
                    Some(at) => vec![self.byte_list(&text[..at])?, self.byte_list(&text[at + 1..])?],
                    None => vec![a],
                };
                self.list(&parts, Term::Nil)
            }
            Shim::Append => {
                let items = self.proper_list(a)?;
                self.list(&items, b)
            }
            Shim::ListToTuple => {
                let items = self.proper_list(a)?;
                self.tuple(items)
            }
            Shim::Sublist => self.sublist(a, b, c),
            Shim::Nth => {
                let items = self.proper_list(b)?;
                let Term::Int(n) = a else { return function_clause() };
                match usize::try_from(n).ok().and_then(|n| n.checked_sub(1)).and_then(|n| items.get(n)) {
                    Some(&v) => Ok(v),
                    None => function_clause(),
                }
            }
            Shim::AtomicsNew => {
                let Term::Int(n) = a else { return badarg() };
                if b != Term::Nil {
                    return unmodelled("atomics options");
                }
                let Ok(n) = usize::try_from(n) else { return badarg() };
                if n == 0 {
                    return badarg();
                }
                self.charge(n.saturating_mul(8))?;
                self.resource(Resource::Atomics(vec![0; n]))
            }
            Shim::AtomicsPut => {
                let (r, i) = self.atomics(a, b)?;
                let Term::Int(v) = c else { return badarg() };
                let Ok(v) = i64::try_from(v) else { return badarg() };
                if let Resource::Atomics(cells) = &mut self.resources[r] {
                    cells[i] = v;
                }
                self.atom("ok")
            }
            Shim::AtomicsGet => {
                let (r, i) = self.atomics(a, b)?;
                match &self.resources[r] {
                    Resource::Atomics(cells) => Ok(Term::Int(i128::from(cells[i]))),
                    Resource::Ets(_) => badarg(),
                }
            }
            Shim::AtomicsInfo => match a {
                Term::Ref(r) => match &self.resources[r as usize] {
                    Resource::Atomics(cells) => Ok(Term::AtomicsInfo(cells.len() as i128)),
                    Resource::Ets(_) => badarg(),
                },
                _ => badarg(),
            },
            Shim::MapsGet => match b {
                Term::AtomicsInfo(size) if self.atom_text(a)? == "size" => Ok(Term::Int(size)),
                _ => unmodelled("maps:get of anything but an atomics size"),
            },
            Shim::EtsNew => {
                if b != Term::Nil {
                    return unmodelled("ets options");
                }
                self.atom_text(a)?;
                self.resource(Resource::Ets(Default::default()))
            }
            Shim::EtsInsert => {
                let r = self.table(a)?;
                let Term::Tuple(t) = b else { return unmodelled("ets:insert of a list of objects") };
                let &[Term::Int(key), _] = &self.heap.tuples[t as usize][..] else {
                    return unmodelled("an ets object that is not {Integer, Value}");
                };
                self.charge(96)?;
                if let Resource::Ets(rows) = &mut self.resources[r] {
                    rows.insert(key, self.heap.tuples[t as usize][1]);
                }
                self.atom("true")
            }
            Shim::EtsLookupElement => {
                let r = self.table(a)?;
                let Term::Int(key) = b else { return unmodelled("an ets key that is not an integer") };
                if c != Term::Int(2) {
                    return unmodelled("ets:lookup_element of another position");
                }
                match &self.resources[r] {
                    Resource::Ets(rows) => Ok(rows.get(&key).copied().unwrap_or(d)),
                    Resource::Atomics(_) => badarg(),
                }
            }
            // `apply` is a call, not a value; the rest are not modelled and the
            // loader refused their call sites.
            Shim::Apply
            | Shim::FloatToList
            | Shim::Pow
            | Shim::Sin
            | Shim::Cos
            | Shim::Log
            | Shim::Exp
            | Shim::Atan
            | Shim::Tan => unmodelled(format!("{}:{}", SHIMS[row].module, SHIMS[row].name)),
        }
    }
}

//! Linking: from chunks to a [`Module`] whose every index has been checked.
//!
//! The shape of the code section is fixed:
//!
//! ```text
//!   label L1.  func_info Mod Fun Arity.  label L2.  ...body...   <- function
//!   label L3.  func_info Mod Gun Arity.  label L4.  ...body...   <- function
//!   int_code_end.
//! ```
//!
//! `L2` is the entry: what `call` and the export table name. `L1` only exists
//! for the runtime to report `function_clause`.

use crate::chunks::{self, Atoms, Chunks, Reader};
use crate::decode::{self, Insn, Tables};
use crate::error::{reject, unmodelled, LoadCode, LoadError};
use crate::etf::{self, Literal};
use crate::limits::{Budget, LoadLimits};
use crate::shims::{self, Shim, Use, SHIMS};
use std::collections::{HashMap, HashSet};

/// The `Attr` and `CInf` chunks we write: the empty list.
const ETF_NIL: &[u8] = &[131, 106];
/// The `Meta` chunk we write: `[{enabled_features, []}]`.
const META: &[u8] = &[
    131, 108, 0, 0, 0, 1, 104, 2, 119, 0, 16, 101, 110, 97, 98, 108, 101, 100, 95, 102, 101, 97, 116, 117, 114, 101,
    115, 106, 106,
];

/// Atoms the library shims need whether or not the module names them.
pub(crate) const WELL_KNOWN: [&str; 7] = ["true", "ok", "undefined", "eof", "error", "no_integer", "badarg"];

/// The most Y slots one frame may hold here (we emit at most 255).
pub(crate) const MAX_SLOTS: u32 = 256;

#[derive(Debug)]
pub(crate) struct Function {
    /// Index into the atom table.
    pub name: u32,
    pub arity: u32,
    /// Instruction index of the `func_info` label.
    pub start: usize,
    /// One past the last instruction of the function.
    pub end: usize,
}

impl Function {
    /// The entry label: `label, func_info, label`.
    pub(crate) fn entry(&self) -> usize {
        self.start + 2
    }
}

/// A loaded and checked module. The only thing that can be run.
///
/// Branch and call operands in `code` hold **instruction indices**, not label
/// numbers: linking replaced them.
#[derive(Debug)]
pub struct Module {
    pub(crate) atoms: Atoms,
    pub(crate) code: Vec<Insn>,
    /// Byte offset of each instruction in the `Code` chunk, for reports.
    pub(crate) offsets: Vec<usize>,
    /// Index into [`crate::FORMS`] of each instruction.
    pub(crate) forms: Vec<u8>,
    pub(crate) functions: Vec<Function>,
    /// For each import table row, its row in the shim table.
    pub(crate) imports: Vec<usize>,
    /// `(name, arity)` to function index, for exports.
    pub(crate) exports: HashMap<(u32, u32), usize>,
    pub(crate) literals: Vec<Literal>,
}

impl Module {
    /// The arity of each exported function called `name`, smallest first.
    pub fn export_arities(&self, name: &str) -> Vec<u32> {
        let mut found: Vec<u32> =
            self.exports.keys().filter(|(a, _)| Some(*a) == self.atom(name)).map(|k| k.1).collect();
        found.sort_unstable();
        found
    }

    pub(crate) fn atom(&self, name: &str) -> Option<u32> {
        self.atoms.get(name)
    }

    pub(crate) fn shim(&self, import: u32) -> Shim {
        Shim::of(self.imports[import as usize])
    }

    /// The function holding instruction `pc`.
    pub(crate) fn function_at(&self, pc: usize) -> Option<&Function> {
        self.functions.iter().rev().find(|f| f.start <= pc && pc < f.end)
    }
}

pub(crate) fn load(bytes: &[u8], limits: LoadLimits) -> Result<Module, LoadError> {
    let mut budget = Budget::new(limits);
    let chunks = Chunks::read(bytes)?;

    let mut atoms = chunks::atoms(chunks.require("AtU8")?, &mut budget)?;
    if atoms.text.is_empty() {
        return reject(LoadCode::Index, 0, "no module name atom");
    }
    let atom_count = atoms.text.len() as u32;

    fixed_chunks(&chunks)?;
    let literals = match chunks.get("LitT") {
        None => Vec::new(),
        Some(mut r) => {
            let at = r.offset();
            let size = r.u32()? as usize;
            if size == 0 {
                return unmodelled("an uncompressed LitT", at);
            }
            let data = crate::zlib::inflate_stored(r.take(r.left())?, at, &mut budget)?;
            if data.len() != size {
                return reject(LoadCode::Format, at, "LitT inflates to another size");
            }
            etf::table(&data, at, &mut budget)?
        }
    };

    let imports = imports(chunks.require("ImpT")?, &atoms.text, &mut budget)?;

    let mut r = chunks.require("Code")?;
    let header_at = r.offset();
    let (sub_size, set, max_opcode, label_count, function_count) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?);
    if sub_size != 16 || set != 0 {
        return unmodelled(format!("code header (sub size {sub_size}, instruction set {set})"), header_at);
    }

    let tables = Tables { atoms: atom_count, literals: literals.len() as u32 };
    let (mut code, mut offsets, mut forms) = (Vec::new(), Vec::new(), Vec::new());
    let code_start = r.offset();
    while r.left() > 0 {
        let at = r.offset() - code_start;
        let (opcode, insn) = decode::instruction(&mut r, &tables)?;
        if u32::from(opcode) > max_opcode {
            return reject(LoadCode::Instruction, at, format!("opcode {opcode} is above the declared maximum"));
        }
        budget.push(&mut code, insn, at)?;
        budget.push(&mut offsets, at, at)?;
        budget.push(&mut forms, decode::form_index(opcode).unwrap_or_default() as u8, at)?;
    }

    let functions = functions(&code, &offsets, &atoms.text, &mut budget)?;
    if functions.len() != function_count as usize {
        return reject(LoadCode::Function, header_at, "the function count is wrong");
    }

    // Labels: unique, and within the declared count.
    let mut labels = HashMap::new();
    for (pc, insn) in code.iter().enumerate() {
        if let Insn::Label(n) = *insn {
            if n == 0 || n >= label_count {
                return reject(LoadCode::Label, offsets[pc], format!("label {n} is outside the declared count"));
            }
            budget.entry::<u32, usize>(offsets[pc])?;
            if labels.insert(n, pc).is_some() {
                return reject(LoadCode::Label, offsets[pc], format!("label {n} is defined twice"));
            }
        }
    }

    let mut entries: HashMap<usize, usize> = HashMap::new();
    for (i, f) in functions.iter().enumerate() {
        budget.entry::<usize, usize>(offsets[f.start])?;
        entries.insert(f.entry(), i);
    }
    for f in &functions {
        link(f, &mut code, &offsets, &labels, &entries, &functions, &imports)
            .map_err(|e| e.in_function(&atoms.text[f.name as usize]))?;
    }

    let mut exports = HashMap::new();
    for (table, chunk) in [("ExpT", Some(chunks.require("ExpT")?)), ("LocT", chunks.get("LocT"))] {
        let Some(chunk) = chunk else { continue };
        for ([name, arity, label], at) in chunks::triples(chunk, &mut budget)? {
            let target = labels.get(&label).and_then(|pc| entries.get(pc));
            let Some(&i) = target.filter(|&&i| Some(functions[i].name + 1) == Some(name) && functions[i].arity == arity)
            else {
                return reject(LoadCode::Function, at, format!("a {table} row does not name a function entry"));
            };
            if table == "ExpT" {
                budget.entry::<(u32, u32), usize>(at)?;
                if exports.insert((name - 1, arity), i).is_some() {
                    return reject(LoadCode::Function, at, "a function is exported twice");
                }
            }
        }
    }

    for extra in WELL_KNOWN {
        atoms.add(extra, &mut budget, 0)?;
    }
    // A literal atom must exist at run time. An explicit stack, not recursion.
    let mut pending: Vec<&Literal> = Vec::new();
    for l in &literals {
        budget.push(&mut pending, l, 0)?;
    }
    while let Some(l) = pending.pop() {
        match l {
            Literal::Atom(a) => {
                atoms.add(a, &mut budget, 0)?;
            }
            Literal::List(items) => {
                for item in items {
                    budget.push(&mut pending, item, 0)?;
                }
            }
            _ => {}
        }
    }

    let module = Module { atoms, code, offsets, forms, functions, imports, exports, literals };
    crate::verify::verify(&module, &mut budget)?;
    Ok(module)
}

/// The chunks that carry nothing we act on must be exactly what we write.
fn fixed_chunks(chunks: &Chunks<'_>) -> Result<(), LoadError> {
    let mut strings = chunks.require("StrT")?;
    if strings.left() != 0 {
        return unmodelled("a non-empty StrT", strings.offset());
    }
    strings.take(0)?;
    for (name, want) in [("Attr", ETF_NIL), ("CInf", ETF_NIL), ("Meta", META)] {
        let Some(mut r) = chunks.get(name) else { continue };
        let at = r.offset();
        if r.take(r.left())? != want {
            return unmodelled(format!("{name} contents"), at);
        }
    }
    Ok(())
}

/// Every import must be in the shim table.
fn imports(r: Reader<'_>, atoms: &[String], budget: &mut Budget) -> Result<Vec<usize>, LoadError> {
    let mut all = Vec::new();
    for ([module, name, arity], at) in chunks::triples(r, budget)? {
        let atom = |i: u32| match (i as usize).checked_sub(1).and_then(|i| atoms.get(i)) {
            Some(a) => Ok(a.as_str()),
            None => reject(LoadCode::Index, at, format!("import atom {i} is not in the table")),
        };
        let (module, name) = (atom(module)?, atom(name)?);
        match shims::find(module, name, arity) {
            Some(row) => budget.push(&mut all, row, at)?,
            None => return unmodelled(format!("import {module}:{name}/{arity}"), at),
        }
    }
    Ok(all)
}

/// Split the code into functions and check the preamble of each.
fn functions(
    code: &[Insn],
    offsets: &[usize],
    atoms: &[String],
    budget: &mut Budget,
) -> Result<Vec<Function>, LoadError> {
    if code.last() != Some(&Insn::IntCodeEnd) || code.iter().filter(|i| **i == Insn::IntCodeEnd).count() != 1 {
        return reject(LoadCode::Function, 0, "the code must end with one int_code_end");
    }
    if odd_trailing_labels(&code[..code.len() - 1]) {
        return reject(LoadCode::Label, offsets[code.len() - 2], "a function ends in an odd number of labels");
    }
    let mut all: Vec<Function> = Vec::new();
    let mut seen = HashSet::new();
    for (pc, insn) in code.iter().enumerate() {
        let Insn::FuncInfo { module, function, arity } = *insn else { continue };
        let at = offsets[pc];
        let labelled = |i: usize| matches!(code.get(i), Some(Insn::Label(_)));
        if pc == 0 || !labelled(pc - 1) || !labelled(pc + 1) {
            return reject(LoadCode::Function, at, "func_info must sit between two labels");
        }
        if module != 0 {
            return reject(LoadCode::Function, at, "func_info names another module");
        }
        if arity > 255 {
            return reject(LoadCode::Arity, at, "arity above 255");
        }
        budget.entry::<(u32, u32), ()>(at)?;
        if !seen.insert((function, arity)) {
            let name = &atoms[function as usize];
            return reject(LoadCode::Function, at, format!("{name}/{arity} is defined twice"));
        }
        if odd_trailing_labels(&code[..pc - 1]) {
            return reject(LoadCode::Label, offsets[pc - 2], "a function ends in an odd number of labels");
        }
        if let Some(last) = all.last_mut() {
            last.end = pc - 1;
            if last.end <= last.entry() {
                return reject(LoadCode::Function, at, "an empty function");
            }
        }
        let next = Function { name: function, arity, start: pc - 1, end: code.len() - 1 };
        budget.push(&mut all, next, at)?;
    }
    if all.first().map(|f| f.start) != Some(0) {
        return reject(LoadCode::Function, 0, "code outside any function");
    }
    Ok(all)
}

/// Does `body` end in an odd number of labels?
///
/// OTP 27's loader refuses such a module (`op func_info a a u: no specific
/// operation found`) and loads one where the number is even, whether or not
/// anything jumps to those labels. Measured for 0 to 5 labels before another
/// function and before `int_code_end`; it is how the loader consumes labels,
/// not something the file format says.
fn odd_trailing_labels(body: &[Insn]) -> bool {
    body.iter().rev().take_while(|i| matches!(i, Insn::Label(_))).count() % 2 == 1
}

/// Check every operand of one function that names something else, and turn
/// label numbers into instruction indices.
fn link(
    f: &Function,
    code: &mut [Insn],
    offsets: &[usize],
    labels: &HashMap<u32, usize>,
    entries: &HashMap<usize, usize>,
    functions: &[Function],
    imports: &[usize],
) -> Result<(), LoadError> {
    for pc in f.start..f.end {
        let at = offsets[pc];
        // A branch may land on any label of this function but the func_info one.
        let branch = |target: &mut u32| match labels.get(target) {
            Some(&to) if to > f.start && to < f.end && to != f.start + 1 => {
                *target = to as u32;
                Ok(())
            }
            _ => reject(LoadCode::Label, at, format!("label {target} is not in this function")),
        };
        let import = |index: u32, arity: u32, how: Use| {
            let Some(row) = imports.get(index as usize).map(|&r| &SHIMS[r]) else {
                return reject(LoadCode::Index, at, format!("import {index} is not in the table"));
            };
            if row.arity != arity {
                return reject(LoadCode::Arity, at, format!("{}:{} has arity {}", row.module, row.name, row.arity));
            }
            if row.used_as != how || !row.modelled {
                return unmodelled(format!("call of {}:{}/{}", row.module, row.name, row.arity), at);
            }
            Ok(())
        };
        match &mut code[pc] {
            Insn::Compare { fail, .. } | Insn::TypeTest { fail, .. } => branch(fail)?,
            Insn::Jump { target } => branch(target)?,
            Insn::Call { arity, target } => {
                let callee = labels.get(target).and_then(|pc| Some((*pc, &functions[*entries.get(pc)?])));
                let Some((to, callee)) = callee else {
                    return reject(LoadCode::Label, at, "call to something that is not a function entry");
                };
                if callee.arity != *arity {
                    return reject(LoadCode::Arity, at, "call arity does not match the function");
                }
                *target = to as u32;
            }
            Insn::CallExt { arity, import: index } => import(*index, *arity, Use::Ext)?,
            Insn::GcBif { arity, import: index, .. } => import(*index, u32::from(*arity), Use::Bif)?,
            Insn::Allocate { slots, .. } if *slots >= MAX_SLOTS => {
                return unmodelled("a frame of 256 or more slots", at);
            }
            _ => {}
        }
    }
    Ok(())
}

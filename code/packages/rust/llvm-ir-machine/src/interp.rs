//! The interpreter: one instruction per step, on an explicit frame stack.
//!
//! # Values
//!
//! An SSA name holds an integer (masked to its width), the bits of a double, a
//! pointer, the `{ i64, i1 }` an overflow intrinsic returns, or **poison**.
//! Poison spreads through arithmetic and faults only where SM29a says it is
//! observed: as a pointer, a divisor, a call argument, a branch condition, a
//! return value, or when a byte of it reaches a library function.
//!
//! # Numbers
//!
//! Integer arithmetic wraps at the declared width. Doubles are IEEE 754 with
//! x86-64 NaN behaviour, because that is the pinned triple: an invalid
//! operation makes the default NaN `0xFFF8…`, and a NaN operand is passed on,
//! quieted, first operand first.

use std::io::{Read, Write};

use crate::error::{Poison, UbKind};
use crate::ir::*;
use crate::memory::{Memory, OutOfMemory, Pointer};
use crate::shims::Shim;
use crate::types::*;
use crate::{Host, Limits, Outcome, Report};

/// A value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum V {
    Int(u64),
    F(u64),
    P(Pointer),
    /// `{ i64, i1 }`
    Pair(u64, bool),
    Poison(Poison),
}

/// Why the run stopped before `main` returned.
#[derive(Debug)]
pub(crate) enum Stop {
    Ub(UbKind),
    /// `abort()` or `llvm.trap`.
    Abort,
    Trap,
    Steps,
    Memory,
    /// The ceiling refused an allocator-shim request (SM30).
    Heap,
    Frames,
    Unmodelled(String),
    Io(String),
}

impl From<UbKind> for Stop {
    fn from(k: UbKind) -> Self {
        Stop::Ub(k)
    }
}

impl From<OutOfMemory> for Stop {
    fn from(_: OutOfMemory) -> Self {
        Stop::Memory
    }
}

fn mask(bits: u8) -> u64 {
    u64::MAX >> (64 - u32::from(bits))
}

/// `v`, an `iBITS`, read as signed.
fn signed(v: u64, bits: u8) -> i64 {
    let shift = 64 - u32::from(bits);
    ((v << shift) as i64) >> shift
}

/// The x86-64 result of an operation on doubles whose host result is `r`.
fn ieee(r: f64, a: f64, b: f64) -> u64 {
    const QUIET: u64 = 1 << 51;
    if a.is_nan() {
        a.to_bits() | QUIET
    } else if b.is_nan() {
        b.to_bits() | QUIET
    } else if r.is_nan() {
        0xFFF8_0000_0000_0000
    } else {
        r.to_bits()
    }
}

struct Frame {
    function: usize,
    block: usize,
    ip: usize,
    regs: Vec<V>,
    allocas: Vec<u64>,
    /// Where the caller wants the result.
    dst: Option<u32>,
}

/// C's buffered `stdout`: what `printf` has written and not yet flushed is
/// lost if the program dies.
struct Stdout<'h> {
    sink: &'h mut dyn Write,
    pending: Vec<u8>,
    /// Some unflushed bytes have already reached the sink.
    spilled: bool,
}

/// What `malloc` and the collector promise on x86-64.
const HEAP_ALIGN: u64 = 16;

/// How much unflushed output a real C library is assumed to hold at least.
const BUFFER: usize = 4096;

impl Stdout<'_> {
    fn put(&mut self, bytes: &[u8]) -> Result<(), Stop> {
        self.pending.extend_from_slice(bytes);
        if self.pending.len() > BUFFER {
            self.drain()?;
            self.spilled = true;
        }
        Ok(())
    }

    fn drain(&mut self) -> Result<(), Stop> {
        self.sink.write_all(&self.pending).map_err(|e| Stop::Io(e.to_string()))?;
        self.pending.clear();
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Stop> {
        self.drain()?;
        self.spilled = false;
        self.sink.flush().map_err(|e| Stop::Io(e.to_string()))
    }
}

struct Machine<'m, 'h> {
    module: &'m Module,
    memory: Memory,
    globals: Vec<u64>,
    frames: Vec<Frame>,
    stdin: &'h mut dyn Read,
    peeked: Option<u8>,
    stdout: Stdout<'h>,
    stderr: &'h mut dyn Write,
    steps: u64,
    limits: Limits,
}

/// Run `function` with `args` to the end.
pub(crate) fn run(module: &Module, function: usize, args: &[u64], host: Host<'_>, limits: Limits) -> Report {
    let mut m = Machine {
        module,
        memory: Memory::new(limits.memory),
        globals: Vec::new(),
        frames: Vec::new(),
        stdin: host.stdin,
        peeked: None,
        stdout: Stdout { sink: host.stdout, pending: Vec::new(), spilled: false },
        stderr: host.stderr,
        steps: 0,
        limits,
    };
    let result = m.start(function, args).and_then(|()| m.execute());
    let (mut function_name, mut line) = (module.functions[function].name.clone(), 0);
    if let Some(f) = m.frames.last() {
        let f_ir = &module.functions[f.function];
        function_name = f_ir.name.clone();
        line = f_ir.blocks[f.block].insts.get(f.ip.saturating_sub(1)).map_or(0, |i| i.line);
    }
    let outcome = match result {
        Ok(value) => m.stdout.flush().map_or_else(Outcome::from, |()| Outcome::Returned(value)),
        // A death by signal loses what stdio still buffered. If part of it
        // has already left, what a real run shows is the C library's choice.
        Err(Stop::Abort | Stop::Trap) if m.stdout.spilled => {
            Outcome::Unmodelled("more than 4096 unflushed bytes at a crash".into())
        }
        Err(stop @ (Stop::Abort | Stop::Trap)) => Outcome::from(stop),
        Err(stop) => {
            // Not a real process death: keep the output for the report.
            let _ = m.stdout.flush();
            Outcome::from(stop)
        }
    };
    Report { outcome, function: function_name, line, steps: m.steps }
}

impl From<Stop> for Outcome {
    fn from(stop: Stop) -> Self {
        match stop {
            Stop::Ub(k) => Outcome::Ub(k),
            Stop::Abort => Outcome::Aborted,
            Stop::Trap => Outcome::Trapped,
            Stop::Steps => Outcome::Limit(crate::Limit::Steps),
            Stop::Memory => Outcome::Limit(crate::Limit::Memory),
            Stop::Heap => Outcome::Limit(crate::Limit::Heap),
            Stop::Frames => Outcome::Limit(crate::Limit::Frames),
            Stop::Unmodelled(w) => Outcome::Unmodelled(w),
            Stop::Io(e) => Outcome::HostError(e),
        }
    }
}

impl Machine<'_, '_> {
    fn tick(&mut self, n: u64) -> Result<(), Stop> {
        self.steps = self.steps.saturating_add(n);
        if self.steps > self.limits.steps {
            Err(Stop::Steps)
        } else {
            Ok(())
        }
    }

    fn start(&mut self, function: usize, args: &[u64]) -> Result<(), Stop> {
        let module = self.module;
        for g in &module.globals {
            let base = self.memory.alloc(g.size, g.align, &g.init, true, g.constant)?;
            self.globals.push(base);
        }
        let f = &module.functions[function];
        if args.len() != f.params {
            return Err(Stop::Unmodelled("an entry point with other parameters".into()));
        }
        let args = args
            .iter()
            .zip(&f.values)
            .map(|(a, ty)| module.types.int_bits(*ty).map(|b| V::Int(a & mask(b))))
            .collect::<Option<Vec<V>>>()
            .ok_or_else(|| Stop::Unmodelled("a non-integer entry parameter".into()))?;
        self.push(function, args, None)
    }

    fn push(&mut self, function: usize, mut regs: Vec<V>, dst: Option<u32>) -> Result<(), Stop> {
        if self.frames.len() >= self.limits.frames {
            return Err(Stop::Frames);
        }
        let values = self.module.functions[function].values.len();
        // Filling the registers is work in proportion to their number, so a
        // call of a function with many values is not one step.
        self.tick(values as u64 / 64)?;
        self.memory.charge(frame_cost(values))?;
        regs.resize(values, V::Poison(Poison::Uninitialised));
        self.frames.push(Frame { function, block: 0, ip: 0, regs, allocas: Vec::new(), dst });
        Ok(())
    }

    fn frame(&mut self) -> Result<&mut Frame, Stop> {
        self.frames.last_mut().ok_or_else(|| Stop::Unmodelled("no frame".into()))
    }

    fn value(&mut self, op: Operand, ty: TyId) -> Result<V, Stop> {
        Ok(match op {
            Operand::Local(v) => self.frame()?.regs[v as usize],
            Operand::Int(n) => V::Int(n as u64 & mask(self.module.types.int_bits(ty).unwrap_or(64))),
            Operand::Double(bits) => V::F(bits),
            Operand::Null => V::P(Pointer { addr: 0, base: 0 }),
            Operand::Global(g) => {
                let base = self.globals[g as usize];
                V::P(Pointer { addr: base, base })
            }
        })
    }

    fn set(&mut self, dst: Option<u32>, v: V) -> Result<(), Stop> {
        if let Some(d) = dst {
            self.frame()?.regs[d as usize] = v;
        }
        Ok(())
    }

    /// Enter `target` from the current block: all `phi`s read, then all write.
    fn jump(&mut self, target: u32) -> Result<(), Stop> {
        let module = self.module;
        let (function, from) = {
            let f = self.frame()?;
            (f.function, f.block as u32)
        };
        let insts = &module.functions[function].blocks[target as usize].insts;
        let mut writes = Vec::new();
        for inst in insts {
            let Op::Phi { ty, incoming } = &inst.op else { break };
            // The parser sorted the entries by predecessor, so a wide `phi`
            // costs a search, not a scan, on every jump.
            let Ok(edge) = incoming.binary_search_by_key(&from, |(_, b)| *b) else {
                return Err(Stop::Unmodelled("phi without the edge taken".into()));
            };
            writes.push((inst.dst, self.value(incoming[edge].0, *ty)?));
        }
        self.tick(writes.len() as u64)?;
        let skip = writes.len();
        for (dst, v) in writes {
            self.set(dst, v)?;
        }
        let f = self.frame()?;
        f.block = target as usize;
        f.ip = skip;
        Ok(())
    }

    /// Run until the outermost frame returns; the value is its exit word.
    fn execute(&mut self) -> Result<u64, Stop> {
        let module = self.module;
        loop {
            self.tick(1)?;
            let (function, block, ip) = {
                let f = self.frame()?;
                f.ip += 1;
                (f.function, f.block, f.ip - 1)
            };
            let inst = &module.functions[function].blocks[block].insts[ip];
            let dst = inst.dst;
            match &inst.op {
                Op::Bin { op, ty, a, b } => {
                    let bits = module.types.int_bits(*ty).unwrap_or(64);
                    let (a, b) = (self.value(*a, *ty)?, self.value(*b, *ty)?);
                    let v = binary(*op, bits, a, b)?;
                    self.set(dst, v)?;
                }
                Op::FBin { op, a, b } => {
                    let v = match (self.value(*a, DOUBLE)?, self.value(*b, DOUBLE)?) {
                        (V::F(a), V::F(b)) => {
                            let (a, b) = (f64::from_bits(a), f64::from_bits(b));
                            let r = match op {
                                FBinOp::Add => a + b,
                                FBinOp::Sub => a - b,
                                FBinOp::Mul => a * b,
                                FBinOp::Div => a / b,
                                // C's `fmod`, which is what `%` computes.
                                FBinOp::Rem => a % b,
                            };
                            V::F(ieee(r, a, b))
                        }
                        (V::Poison(p), _) | (_, V::Poison(p)) => V::Poison(p),
                        _ => return Err(shape()),
                    };
                    self.set(dst, v)?;
                }
                Op::FNeg { a } => {
                    let v = match self.value(*a, DOUBLE)? {
                        // A sign flip, NaN payload and all.
                        V::F(a) => V::F(a ^ (1 << 63)),
                        other => other,
                    };
                    self.set(dst, v)?;
                }
                Op::ICmp { pred, ty, a, b } => {
                    let bits = module.types.int_bits(*ty).unwrap_or(64);
                    let v = match (self.value(*a, *ty)?, self.value(*b, *ty)?) {
                        (V::Int(a), V::Int(b)) => {
                            let (sa, sb) = (signed(a, bits), signed(b, bits));
                            V::Int(u64::from(match pred {
                                ICmp::Eq => a == b,
                                ICmp::Ne => a != b,
                                ICmp::Slt => sa < sb,
                                ICmp::Sle => sa <= sb,
                                ICmp::Sgt => sa > sb,
                                ICmp::Sge => sa >= sb,
                                ICmp::Ult => a < b,
                                ICmp::Ule => a <= b,
                                ICmp::Ugt => a > b,
                                ICmp::Uge => a >= b,
                            }))
                        }
                        (V::Poison(p), _) | (_, V::Poison(p)) => V::Poison(p),
                        _ => return Err(shape()),
                    };
                    self.set(dst, v)?;
                }
                Op::FCmp { pred, a, b } => {
                    let v = match (self.value(*a, DOUBLE)?, self.value(*b, DOUBLE)?) {
                        (V::F(a), V::F(b)) => {
                            let (a, b) = (f64::from_bits(a), f64::from_bits(b));
                            // Every one of these is *ordered*: false on NaN.
                            // `one` is not `!=`, which is true on NaN, so
                            // clippy's suggestion would be wrong here.
                            #[allow(clippy::double_comparisons)]
                            V::Int(u64::from(match pred {
                                FCmp::Oeq => a == b,
                                FCmp::One => a < b || a > b,
                                FCmp::Olt => a < b,
                                FCmp::Ole => a <= b,
                                FCmp::Ogt => a > b,
                                FCmp::Oge => a >= b,
                            }))
                        }
                        (V::Poison(p), _) | (_, V::Poison(p)) => V::Poison(p),
                        _ => return Err(shape()),
                    };
                    self.set(dst, v)?;
                }
                Op::Cast { op, from, to, a } => {
                    let a = self.value(*a, *from)?;
                    let v = self.cast(*op, *from, *to, a)?;
                    self.set(dst, v)?;
                }
                Op::Alloca { ty } => {
                    let (size, align) = (module.types.size(*ty), module.types.align(*ty));
                    let base = self.memory.alloc(size, align, &[], false, false)?;
                    self.tick(module.types.size(*ty) / 64)?;
                    self.frame()?.allocas.push(base);
                    self.set(dst, V::P(Pointer { addr: base, base }))?;
                }
                Op::Load { ty, ptr } => {
                    let p = self.pointer(*ptr)?;
                    let (size, align) = (module.types.size(*ty), module.types.align(*ty));
                    let kept = self.memory.pointer_base(p);
                    let (bytes, bad) = self.memory.read(p, size, align)?;
                    let v = match bad {
                        Some(why) => V::Poison(why),
                        None => {
                            let mut word = [0u8; 8];
                            word[..bytes.len()].copy_from_slice(bytes);
                            let word = u64::from_le_bytes(word);
                            match module.types.get(*ty) {
                                Ty::Int(b) => V::Int(word & mask(*b)),
                                Ty::Double => V::F(word),
                                // A pointer comes back with the object it was
                                // derived from, if a pointer store put it there.
                                _ => V::P(Pointer { addr: word, base: kept }),
                            }
                        }
                    };
                    self.set(dst, v)?;
                }
                Op::Store { ty, value, ptr } => {
                    let v = self.value(*value, *ty)?;
                    let p = self.pointer(*ptr)?;
                    let (size, align) = (module.types.size(*ty), module.types.align(*ty));
                    let word = match v {
                        V::Int(w) | V::F(w) => w,
                        V::P(q) => q.addr,
                        V::Poison(why) => {
                            self.memory.write_poison(p, size, align, why)?;
                            continue;
                        }
                        V::Pair(..) => return Err(shape()),
                    };
                    self.memory.write(p, &word.to_le_bytes()[..size as usize], align)?;
                    if let V::P(q) = v {
                        self.memory.keep_pointer(p, q.base)?;
                    }
                }
                Op::Gep { inbounds, elem, ptr, index_ty, index } => {
                    let bits = module.types.int_bits(*index_ty).unwrap_or(64);
                    let v = match (self.value(*ptr, PTR)?, self.value(*index, *index_ty)?) {
                        (V::P(p), V::Int(i)) => {
                            self.gep(p, signed(i, bits), module.types.size(*elem), *inbounds)
                        }
                        (V::Poison(w), _) | (_, V::Poison(w)) => V::Poison(w),
                        _ => return Err(shape()),
                    };
                    self.set(dst, v)?;
                }
                Op::Select { cond, ty, a, b } => {
                    let v = match self.value(*cond, I1)? {
                        // Only the chosen arm matters.
                        V::Int(c) => self.value(if c & 1 == 1 { *a } else { *b }, *ty)?,
                        V::Poison(w) => V::Poison(w),
                        _ => return Err(shape()),
                    };
                    self.set(dst, v)?;
                }
                Op::Phi { .. } => return Err(Stop::Unmodelled("phi reached without an edge".into())),
                Op::ExtractValue { agg_ty, agg, index } => {
                    let v = match self.value(*agg, *agg_ty)? {
                        V::Pair(word, flag) => V::Int(if *index == 0 { word } else { u64::from(flag) }),
                        V::Poison(w) => V::Poison(w),
                        _ => return Err(Stop::Unmodelled("extractvalue of this aggregate".into())),
                    };
                    self.set(dst, v)?;
                }
                Op::Call { callee, args, .. } => {
                    let mut values = Vec::with_capacity(args.len());
                    for (ty, a) in args {
                        match self.value(*a, *ty)? {
                            V::Poison(w) => return Err(UbKind::PoisonArgument(w).into()),
                            v => values.push(v),
                        }
                    }
                    // What a variadic callee reads is named by the call.
                    let second = args.get(1).map(|(t, _)| *t);
                    match callee {
                        Callee::Function(f) => self.push(*f as usize, values, dst)?,
                        Callee::Extern(e) => {
                            let ext = &module.externs[*e as usize];
                            let v = self.shim(crate::shims::SHIMS[ext.shim].shim, &values, second)?;
                            if ext.noreturn {
                                return Err(UbKind::NoReturnReturned.into());
                            }
                            if let Some(v) = v {
                                self.set(dst, v)?;
                            }
                        }
                    }
                }
                Op::Br { target } => self.jump(*target)?,
                Op::CondBr { cond, then, otherwise } => match self.value(*cond, I1)? {
                    V::Int(c) => self.jump(if c & 1 == 1 { *then } else { *otherwise })?,
                    V::Poison(w) => return Err(UbKind::PoisonBranch(w).into()),
                    _ => return Err(shape()),
                },
                Op::Ret { value } => {
                    let v = match value {
                        Some((ty, op)) => Some(self.value(*op, *ty)?),
                        None => None,
                    };
                    if let Some(V::Poison(w)) = v {
                        return Err(UbKind::PoisonReturn(w).into());
                    }
                    if module.functions[function].noreturn {
                        return Err(UbKind::NoReturnReturned.into());
                    }
                    let Some(done) = self.frames.pop() else { return Err(shape()) };
                    for base in done.allocas {
                        self.memory.kill(base);
                    }
                    self.memory.refund(frame_cost(done.regs.len()));
                    if self.frames.is_empty() {
                        return match v {
                            Some(V::Int(w) | V::F(w)) => Ok(w),
                            // A `void @main` run as a process: the exit
                            // status is whatever its caller finds in the
                            // return register, so there is no answer to give.
                            None if self.module.functions[done.function].name == "main" => {
                                Err(UbKind::NoExitStatus.into())
                            }
                            None => Ok(0),
                            // An address or an aggregate is not an exit word.
                            Some(_) => Err(Stop::Unmodelled("an entry point returning a pointer or an aggregate".into())),
                        };
                    }
                    if let Some(v) = v {
                        self.set(done.dst, v)?;
                    }
                }
                Op::Unreachable => return Err(UbKind::Unreachable.into()),
            }
        }
    }

    fn pointer(&mut self, op: Operand) -> Result<Pointer, Stop> {
        match self.value(op, PTR)? {
            V::P(p) => Ok(p),
            V::Poison(w) => Err(UbKind::PoisonPointer(w).into()),
            _ => Err(shape()),
        }
    }

    /// `p + index * size`. `inbounds` demands that the base and the result
    /// lie in one object (its end included) without signed overflow.
    fn gep(&self, p: Pointer, index: i64, size: u64, inbounds: bool) -> V {
        let offset = i64::try_from(size).ok().and_then(|s| index.checked_mul(s));
        let addr = p.addr.wrapping_add(offset.unwrap_or_else(|| index.wrapping_mul(size as i64)) as u64);
        if inbounds && offset != Some(0) {
            let inside = offset.is_some()
                && self.memory.object_of(p).is_some_and(|(base, len, live)| {
                    live && p.addr >= base && p.addr - base <= len && addr >= base && addr - base <= len
                });
            if !inside {
                return V::Poison(Poison::InboundsGep);
            }
        }
        // Keep the provenance, so walking into a neighbour is still caught.
        let base = if p.base != 0 { p.base } else { self.memory.object_of(p).map_or(0, |o| o.0) };
        V::P(Pointer { addr, base })
    }

    fn cast(&mut self, op: CastOp, from: TyId, to: TyId, a: V) -> Result<V, Stop> {
        let types = &self.module.types;
        let (from_bits, to_bits) = (types.int_bits(from).unwrap_or(64), types.int_bits(to).unwrap_or(64));
        if let V::Poison(w) = a {
            return Ok(V::Poison(w));
        }
        Ok(match (op, a) {
            (CastOp::Trunc | CastOp::Zext, V::Int(v)) => V::Int(v & mask(to_bits)),
            (CastOp::Sext, V::Int(v)) => V::Int(signed(v, from_bits) as u64 & mask(to_bits)),
            (CastOp::Bitcast, V::Int(v)) => V::F(v),
            (CastOp::Bitcast, V::F(v)) => V::Int(v),
            (CastOp::PtrToInt, V::P(p)) => V::Int(p.addr & mask(to_bits)),
            (CastOp::IntToPtr, V::Int(v)) => V::P(Pointer { addr: v, base: 0 }),
            (CastOp::SiToFp, V::Int(v)) => V::F((signed(v, from_bits) as f64).to_bits()),
            (CastOp::FpToSi, V::F(v)) => {
                // Toward zero; NaN and anything outside `iN` are poison.
                let t = f64::from_bits(v).trunc();
                let limit = 2f64.powi(i32::from(to_bits) - 1);
                if t >= -limit && t < limit {
                    V::Int(t as i64 as u64 & mask(to_bits))
                } else {
                    V::Poison(Poison::FpToInt)
                }
            }
            _ => return Err(shape()),
        })
    }

    // ── Shims ────────────────────────────────────────────────────────────

    /// `len` bytes at `addr`, for a library function to consume: an unwritten
    /// or poisoned byte is observed here.
    fn bytes(&mut self, p: Pointer, len: u64) -> Result<Vec<u8>, Stop> {
        self.tick(len / 16)?;
        let (bytes, bad) = self.memory.read(p, len, 1)?;
        match bad {
            Some(w) => Err(UbKind::PoisonByte(w).into()),
            None => Ok(bytes.to_vec()),
        }
    }

    /// A C `*(int64_t *)handle` read.
    fn word_at(&mut self, addr: u64) -> Result<u64, Stop> {
        let (bytes, bad) = self.memory.read(Pointer { addr, base: 0 }, 8, 8)?;
        if let Some(w) = bad {
            return Err(UbKind::PoisonByte(w).into());
        }
        let mut word = [0u8; 8];
        word.copy_from_slice(bytes);
        Ok(u64::from_le_bytes(word))
    }

    /// `twig_str_len_checked`: the header, or -1 for null or a negative one.
    fn str_len(&mut self, handle: u64) -> Result<i64, Stop> {
        if handle == 0 {
            return Ok(-1);
        }
        Ok((self.word_at(handle)? as i64).max(-1))
    }

    fn str_bytes(&mut self, handle: u64, start: u64, len: u64) -> Result<Vec<u8>, Stop> {
        if len == 0 {
            return Ok(Vec::new());
        }
        self.bytes(Pointer { addr: handle.wrapping_add(8).wrapping_add(start), base: 0 }, len)
    }

    /// A zeroed heap block, or 0 for `n <= 0` (the C allocators' contract).
    ///
    /// The one place a full heap is told from any other memory ending: the
    /// ceiling refusing *this* request is [`Stop::Heap`]. A size no ceiling
    /// could satisfy is [`Stop::Memory`] like every other charge.
    fn heap(&mut self, n: i64) -> Result<u64, Stop> {
        if n <= 0 {
            return Ok(0);
        }
        self.tick(n as u64 / 64)?;
        self.memory.alloc(n as u64, HEAP_ALIGN, &[], true, false).map_err(|why| match why {
            OutOfMemory::OverBudget => Stop::Heap,
            OutOfMemory::Unavailable => Stop::Memory,
        })
    }

    /// A fresh `[i64 len][bytes]` string block.
    fn new_string(&mut self, bytes: &[u8]) -> Result<u64, Stop> {
        let len = bytes.len() as u64;
        let handle = self.heap(i64::try_from(len.saturating_add(8)).map_err(|_| Stop::Memory)?)?;
        let mut block = len.to_le_bytes().to_vec();
        block.extend_from_slice(bytes);
        self.memory.write(Pointer { addr: handle, base: handle }, &block, 8)?;
        Ok(handle)
    }

    /// The runtime's `__twig_trap(kind)`: flush, name the kind, abort.
    fn runtime_trap(&mut self, kind: &str) -> Stop {
        if let Err(e) = self.stdout.flush() {
            return e;
        }
        match writeln!(self.stderr, "trap: {kind}") {
            Ok(()) => Stop::Abort,
            Err(e) => Stop::Io(e.to_string()),
        }
    }

    fn getc(&mut self) -> Result<Option<u8>, Stop> {
        if let Some(c) = self.peeked.take() {
            return Ok(Some(c));
        }
        let mut one = [0u8];
        loop {
            match self.stdin.read(&mut one) {
                Ok(0) => return Ok(None),
                Ok(_) => return Ok(Some(one[0])),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(Stop::Io(e.to_string())),
            }
        }
    }

    /// C's `fgets(buf, size, stdin)`: at most `size - 1` bytes, newline kept.
    fn fgets(&mut self, size: usize) -> Result<Option<Vec<u8>>, Stop> {
        let mut line = Vec::new();
        while line.len() < size - 1 {
            self.tick(1)?;
            let Some(c) = self.getc()? else { break };
            line.push(c);
            if c == b'\n' {
                break;
            }
        }
        Ok((!line.is_empty()).then_some(line))
    }

    /// Run one library function. `second` is the written type of the second
    /// argument, which `printf`'s conversion must match.
    fn shim(&mut self, shim: Shim, args: &[V], second: Option<TyId>) -> Result<Option<V>, Stop> {
        let int = |i: usize| match args.get(i) {
            Some(V::Int(v)) => Ok(*v),
            _ => Err(shape()),
        };
        let ptr = |i: usize| match args.get(i) {
            Some(V::P(p)) => Ok(*p),
            _ => Err(shape()),
        };
        let double = |i: usize| match args.get(i) {
            Some(V::F(v)) => Ok(f64::from_bits(*v)),
            _ => Err(shape()),
        };
        let word = |w: u64| Ok(Some(V::Int(w)));
        // `#t` and `#f` in the tagged-word representation.
        let tagged = |b: bool| word(if b { 5 } else { 3 });
        match shim {
            Shim::PrintI64 => {
                let text = format!("{}\n", int(0)? as i64);
                self.stdout.put(text.as_bytes())?;
                Ok(None)
            }
            Shim::PrintStr => {
                let len = int(1)? as i64;
                if len > 0 {
                    let bytes = self.bytes(ptr(0)?, len as u64)?;
                    self.stdout.put(&bytes)?;
                }
                Ok(None)
            }
            Shim::Printf => {
                // Only the `"%lld"` that `@__iir_write_i64` uses.
                // Read it as `printf` would, a byte at a time: a shorter
                // format such as `"%d"` ends before five bytes, and is a
                // format we do not model rather than an out-of-bounds read.
                let p = ptr(0)?;
                for (i, want) in b"%lld\0".iter().enumerate() {
                    let at = Pointer { addr: p.addr.wrapping_add(i as u64), base: p.base };
                    if self.bytes(at, 1)? != [*want] {
                        return Err(Stop::Unmodelled("a printf format other than %lld".into()));
                    }
                }
                // `%lld` reads a `long long`: passing any other type is
                // undefined behaviour in C, whatever the bits hold.
                let (Some(V::Int(v)), 2, Some(I64)) = (args.get(1), args.len(), second) else {
                    return Err(UbKind::BadFormat.into());
                };
                let text = (*v as i64).to_string();
                self.stdout.put(text.as_bytes())?;
                Ok(Some(V::Int(text.len() as u64)))
            }
            Shim::Fflush => {
                if ptr(0)?.addr != 0 {
                    return Err(Stop::Unmodelled("fflush of a stream".into()));
                }
                self.stdout.flush()?;
                word(0)
            }
            Shim::Write => {
                // Unbuffered; only standard error.
                if int(0)? != 2 {
                    return Err(Stop::Unmodelled("write to a descriptor other than 2".into()));
                }
                let len = int(2)?;
                let bytes = self.bytes(ptr(1)?, len)?;
                self.stderr.write_all(&bytes).map_err(|e| Stop::Io(e.to_string()))?;
                word(len)
            }
            Shim::Abort => Err(Stop::Abort),
            Shim::Trap => Err(Stop::Trap),
            Shim::Putchar => {
                let c = int(0)? as u8;
                self.stdout.put(&[c])?;
                word(u64::from(c))
            }
            Shim::Getchar => {
                let c = self.getc()?.map_or(mask(32), u64::from);
                word(c)
            }
            Shim::InputMore => {
                self.peeked = self.getc()?;
                word(u64::from(self.peeked.is_some()))
            }
            Shim::InputI64 => {
                let Some(line) = self.fgets(64)? else { return word(0) };
                word(scan_i64(&line)? as u64)
            }
            Shim::InputStr => {
                let line = self.fgets(4096)?.unwrap_or_default();
                // `strlen`, then one newline off.
                let line = line.split(|c| *c == 0).next().unwrap_or_default();
                let line = line.strip_suffix(b"\n").unwrap_or(line);
                word(self.new_string(line)?)
            }
            Shim::StrIndex => {
                let (s, i) = (int(0)?, int(1)? as i64);
                let len = self.str_len(s)?;
                if len < 0 {
                    return Err(Stop::Abort);
                }
                if i < 0 || i >= len {
                    return Err(self.runtime_trap("Trap.Bounds"));
                }
                word(u64::from(self.str_bytes(s, i as u64, 1)?[0]))
            }
            Shim::StrSlice => {
                let (s, start, end) = (int(0)?, int(1)? as i64, int(2)? as i64);
                let len = self.str_len(s)?;
                if len < 0 {
                    return Err(Stop::Abort);
                }
                if start < 0 || end < start || end > len {
                    return Err(self.runtime_trap("Trap.Bounds"));
                }
                let bytes = self.str_bytes(s, start as u64, (end - start) as u64)?;
                word(self.new_string(&bytes)?)
            }
            Shim::StrConcat => {
                let (a, b, max) = (int(0)?, int(1)?, int(2)? as i64);
                let (la, lb) = (self.str_len(a)?.max(0), self.str_len(b)?.max(0));
                if max < 0 || lb > max || la > max - lb {
                    return Err(self.runtime_trap("Trap.Overflow"));
                }
                let mut bytes = self.str_bytes(a, 0, la as u64)?;
                bytes.extend(self.str_bytes(b, 0, lb as u64)?);
                word(self.new_string(&bytes)?)
            }
            Shim::StrEq => {
                let (a, b) = (int(0)?, int(1)?);
                if a == 0 || b == 0 {
                    return word(0);
                }
                let (la, lb) = (self.word_at(a)? as i64, self.word_at(b)? as i64);
                if la < 0 || la != lb {
                    return word(0);
                }
                let (x, y) = (self.str_bytes(a, 0, la as u64)?, self.str_bytes(b, 0, lb as u64)?);
                word(u64::from(x == y))
            }
            Shim::StrCmp => {
                let (a, b) = (int(0)?, int(1)?);
                let (la, lb) = (self.str_len(a)?.max(0), self.str_len(b)?.max(0));
                let (x, y) = (self.str_bytes(a, 0, la as u64)?, self.str_bytes(b, 0, lb as u64)?);
                // Byte slices order as `memcmp`, then by length.
                word(x.cmp(&y) as i64 as u64)
            }
            Shim::AllocBytes | Shim::AllocRefArrayBytes | Shim::GcAlloc => {
                let n = int(0)? as i64;
                word(self.heap(n)?)
            }
            Shim::GcAllocPair => word(self.heap(16)?),
            Shim::GcWriteBarrier | Shim::GcSetAutoMinor => Ok(None),
            Shim::BoxInt => word(int(0)? << 3),
            Shim::UnboxInt => word(((int(0)? as i64) >> 3) as u64),
            Shim::Nil => word(1),
            Shim::Tag => word(int(0)? & 7),
            Shim::IsNil => tagged(int(0)? == 1),
            Shim::IsPair => tagged(int(0)? & 7 == 7),
            Shim::PairNew => {
                let (car, cdr) = (int(0)?, int(1)?);
                let cell = self.heap(16)?;
                let mut both = car.to_le_bytes().to_vec();
                both.extend_from_slice(&cdr.to_le_bytes());
                self.memory.write(Pointer { addr: cell, base: cell }, &both, 8)?;
                word(cell | 7)
            }
            Shim::PairFirst | Shim::PairRest => {
                let pair = int(0)?;
                if pair & 7 != 7 {
                    // Fails closed, in `dynval_runtime.c`'s words
                    // (`lispy_not_a_pair`): flush, name the tag, `abort`.
                    let op = if shim == Shim::PairRest { "dyn_pair_rest" } else { "dyn_pair_first" };
                    let tag = pair & 7;
                    self.stdout.flush()?;
                    writeln!(self.stderr, "{op}: argument with tag {tag} ({}) is not a pair", tag_kind(tag))
                        .map_err(|e| Stop::Io(e.to_string()))?;
                    return Err(Stop::Abort);
                }
                // The word is program data: `-1` clears to the last cell of
                // the address space, and the second field is past it. C wraps
                // to address 0, which `word_at` reports as `NullAccess`.
                let field = if shim == Shim::PairRest { 8 } else { 0 };
                word(self.word_at((pair & !7).wrapping_add(field))?)
            }
            // `sqrt` is correctly rounded by IEEE 754; the roundings are exact.
            Shim::Sqrt => Ok(Some(V::F(ieee(double(0)?.sqrt(), double(0)?, 0.0)))),
            Shim::Floor => Ok(Some(V::F(ieee(double(0)?.floor(), double(0)?, 0.0)))),
            Shim::Truncate => Ok(Some(V::F(ieee(double(0)?.trunc(), double(0)?, 0.0)))),
            Shim::SAddOverflow | Shim::SSubOverflow | Shim::SMulOverflow => {
                let (a, b) = (int(0)? as i64, int(1)? as i64);
                let (r, o) = match shim {
                    Shim::SAddOverflow => a.overflowing_add(b),
                    Shim::SSubOverflow => a.overflowing_sub(b),
                    _ => a.overflowing_mul(b),
                };
                Ok(Some(V::Pair(r as u64, o)))
            }
        }
    }
}

/// `lispy_tag_kind` of `dynval_runtime.c`. Tag 7 is a pair, never refused.
fn tag_kind(tag: u64) -> &'static str {
    match tag {
        0 => "int",
        1 => "nil",
        2 => "symbol",
        3 => "#f",
        5 => "#t",
        7 => "heap object",
        _ => "unused tag",
    }
}

/// What a frame's registers cost against the memory ceiling.
fn frame_cost(values: usize) -> u64 {
    64 + 24 * values as u64
}

/// A value of the wrong shape: the checker should make this impossible, and if
/// it does not, the run says so instead of guessing.
fn shape() -> Stop {
    Stop::Unmodelled("a value of an unexpected shape".into())
}

/// `sscanf(line, "%lld", &v)` with `v` starting at 0.
fn scan_i64(line: &[u8]) -> Result<i64, Stop> {
    let mut rest = line.iter().skip_while(|c| c.is_ascii_whitespace() || **c == 0x0b).peekable();
    let negative = rest.peek() == Some(&&b'-');
    if negative || rest.peek() == Some(&&b'+') {
        rest.next();
    }
    let mut v: i128 = 0;
    for c in rest.take_while(|c| c.is_ascii_digit()) {
        v = v * 10 + i128::from(c - b'0');
        if v > i128::from(i64::MAX) + 1 {
            break;
        }
    }
    // Out of range is undefined behaviour of `sscanf` itself.
    i64::try_from(if negative { -v } else { v }).map_err(|_| Stop::Unmodelled("sscanf out of range".into()))
}

/// The integer instructions (SM29a).
fn binary(op: BinOp, bits: u8, a: V, b: V) -> Result<V, Stop> {
    use BinOp::*;
    let divides = matches!(op, UDiv | SDiv | URem | SRem);
    let signed_divide = matches!(op, SDiv | SRem);
    let (a, b) = match (a, b) {
        (V::Int(a), V::Int(b)) => (a, b),
        (_, V::Poison(w)) if divides => return Err(UbKind::PoisonDivisor(w).into()),
        // A poison dividend may be `MIN`, and the divisor may be `-1`.
        (V::Poison(w), V::Int(d)) if signed_divide && d == mask(bits) => {
            return Err(UbKind::PoisonDivisor(w).into())
        }
        (V::Poison(_), V::Int(0)) if divides => return Err(UbKind::DivideByZero.into()),
        (V::Poison(w), _) | (_, V::Poison(w)) => return Ok(V::Poison(w)),
        _ => return Err(shape()),
    };
    if divides && b == 0 {
        return Err(UbKind::DivideByZero.into());
    }
    let (sa, sb) = (signed(a, bits), signed(b, bits));
    if signed_divide && sb == -1 && a == 1 << (bits - 1) {
        return Err(UbKind::DivideOverflow.into());
    }
    if matches!(op, Shl | LShr | AShr) && b >= u64::from(bits) {
        return Ok(V::Poison(Poison::ShiftAmount));
    }
    let r = match op {
        Add => a.wrapping_add(b),
        Sub => a.wrapping_sub(b),
        Mul => a.wrapping_mul(b),
        UDiv => a / b,
        URem => a % b,
        SDiv => sa.wrapping_div(sb) as u64,
        SRem => sa.wrapping_rem(sb) as u64,
        Shl => a << b,
        LShr => a >> b,
        AShr => (sa >> b) as u64,
        And => a & b,
        Or => a | b,
        Xor => a ^ b,
    };
    Ok(V::Int(r & mask(bits)))
}

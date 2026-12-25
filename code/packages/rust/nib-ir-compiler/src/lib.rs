use std::collections::HashMap;

use compiler_ir::{IdGenerator, IrInstruction, IrOp, IrOperand, IrProgram};
use nib_type_checker::{NibType, PortBuiltin, TypedAst};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

const REG_RETURN: usize = 1;
const REG_VAR_BASE: usize = 2;
/// Highest virtual register the 4004 back end maps (R12).  R13-R15 are
/// back-end scratch, so a program that needs more registers is rejected.
const REG_MAX: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildConfig {
    pub optimize: bool,
}

#[derive(Debug, Clone)]
pub struct CompileResult {
    pub program: IrProgram,
}

pub fn release_config() -> BuildConfig {
    BuildConfig { optimize: true }
}

/// A Nib construct this (minimal) compiler cannot compile correctly.
///
/// This compiler handles `let`, assignment, `return`, `if` / `else`, `for`,
/// calls, literals, names and the operators `+ +% - == != < <= > >= & &&` over
/// `u4`, `u8` and `bcd`.  It used to *skip* whatever it did not understand and
/// carry on, so a program using it compiled to code that quietly did something
/// else.  Anything it does not handle (`while`, `|`, `^`, `!`, `~`, `+?`, `*`,
/// shifts, static / const reads) is reported here instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    pub message: String,
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "nib-ir-compiler: {}", self.message)
    }
}

impl std::error::Error for CompileError {}

/// Compile a typed Nib AST, reporting unsupported constructs as an error.
pub fn try_compile_nib(ast: TypedAst, _config: BuildConfig) -> Result<CompileResult, CompileError> {
    let mut compiler = Compiler {
        program: IrProgram::new("_start"),
        ids: IdGenerator::new(),
        fn_returns: HashMap::new(),
        fn_params: HashMap::new(),
        return_ty: NibType::U4,
        temp_base: REG_VAR_BASE,
        temp_top: REG_VAR_BASE,
        label_count: 0,
        error: None,
    };
    compiler.compile_program(&ast.root);
    match compiler.error {
        Some(error) => Err(error),
        None => Ok(CompileResult {
            program: compiler.program,
        }),
    }
}

/// Like [`try_compile_nib`] but panics on an unsupported construct (it never
/// silently drops it).  Prefer `try_compile_nib` in new code.
pub fn compile_nib(ast: TypedAst, config: BuildConfig) -> CompileResult {
    match try_compile_nib(ast, config) {
        Ok(result) => result,
        Err(error) => panic!("{error}"),
    }
}

/// A local variable: the virtual register it lives in and its declared type.
///
/// The type matters for `+%`, which wraps at the width of its operands.  We
/// track it ourselves instead of reading `TypedAst::types`, because that map
/// is keyed by node *address* and is silently invalidated whenever the AST is
/// cloned (which `nib-compiler` and `nib-wasm-compiler` both do).
#[derive(Debug, Clone)]
struct Local {
    register: usize,
    ty: NibType,
}

type Locals = HashMap<String, Local>;

struct Compiler {
    program: IrProgram,
    ids: IdGenerator,
    /// Declared return type of every function (types calls and `return`).
    fn_returns: HashMap<String, NibType>,
    /// Declared parameter types of every function (context for call arguments).
    fn_params: HashMap<String, Vec<NibType>>,
    /// Return type of the function being compiled (context for `return`).
    return_ty: NibType,
    /// First register available for expression temporaries in the current
    /// statement (just above the variables), and the next one to hand out.
    temp_base: usize,
    temp_top: usize,
    /// Numbers the labels of `if` / `for`, unique across the whole program.
    label_count: usize,
    /// First unsupported construct seen; compilation continues only so that
    /// the walk finishes, and the result is discarded.
    error: Option<CompileError>,
}

impl Compiler {
    fn unsupported(&mut self, message: String) {
        if self.error.is_none() {
            self.error = Some(CompileError { message });
        }
    }

    fn compile_program(&mut self, root: &GrammarASTNode) {
        for function in function_nodes(root) {
            if let Some(name) = first_name(function) {
                let ret = declared_type(function).unwrap_or(NibType::Void);
                let params = extract_params(function)
                    .into_iter()
                    .map(|(_, ty)| ty)
                    .collect();
                self.fn_params.insert(name.clone(), params);
                self.fn_returns.insert(name, ret);
            }
        }
        self.emit_label("_start");
        if function_nodes(root)
            .iter()
            .any(|node| first_name(node).as_deref() == Some("main"))
        {
            self.emit(IrOp::Call, vec![IrOperand::Label("_fn_main".to_string())]);
        }
        self.emit(IrOp::Halt, vec![]);

        for function in function_nodes(root) {
            self.compile_function(function);
        }
    }

    fn compile_function(&mut self, node: &GrammarASTNode) {
        let Some(function_name) = first_name(node) else {
            return;
        };
        let Some(block) = child_nodes(node)
            .into_iter()
            .find(|child| child.rule_name == "block")
        else {
            return;
        };

        self.emit_label(&format!("_fn_{function_name}"));
        let mut locals = Locals::new();
        let mut next_register = REG_VAR_BASE;
        for (name, ty) in extract_params(node) {
            locals.insert(
                name,
                Local {
                    register: next_register,
                    ty,
                },
            );
            next_register += 1;
        }
        self.return_ty = self
            .fn_returns
            .get(&function_name)
            .cloned()
            .unwrap_or(NibType::U4);
        self.compile_block(block, &mut locals, next_register);
        self.emit(IrOp::Ret, vec![]);
    }

    fn compile_block(
        &mut self,
        block: &GrammarASTNode,
        locals: &mut Locals,
        mut next_register: usize,
    ) -> usize {
        for stmt in child_nodes(block) {
            next_register = self.compile_stmt(stmt, locals, next_register);
        }
        next_register
    }

    fn compile_stmt(
        &mut self,
        stmt: &GrammarASTNode,
        locals: &mut Locals,
        next_register: usize,
    ) -> usize {
        if stmt.rule_name == "stmt" {
            if let Some(inner) = child_nodes(stmt).first() {
                return self.compile_stmt(inner, locals, next_register);
            }
            return next_register;
        }

        // Each statement starts with a clean pool of temporaries above the
        // variables declared so far.
        self.temp_base = next_register;
        self.temp_top = next_register;

        match stmt.rule_name.as_str() {
            "let_stmt" => self.compile_let(stmt, locals, next_register),
            "assign_stmt" => {
                if let Some(name) = first_name(stmt) {
                    if let Some(local) = locals.get(&name).cloned() {
                        if let Some(expr) = expression_children(stmt).first() {
                            self.emit_expr_into(expr, local.register, locals, &local.ty);
                        }
                    } else {
                        self.unsupported(format!("assignment to unknown variable `{name}`"));
                    }
                }
                next_register
            }
            "return_stmt" => {
                if let Some(expr) = expression_children(stmt).first() {
                    let ty = self.return_ty.clone();
                    self.emit_expr_into(expr, REG_RETURN, locals, &ty);
                }
                // A `return` leaves the function here, even from inside an
                // `if` or `for`.
                self.emit(IrOp::Ret, vec![]);
                next_register
            }
            "expr_stmt" => {
                if let Some(expr) = expression_children(stmt).first() {
                    self.emit_expr_into(expr, REG_RETURN, locals, &NibType::U4);
                }
                next_register
            }
            "if_stmt" => self.compile_if(stmt, locals, next_register),
            "for_stmt" => self.compile_for(stmt, locals, next_register),
            // Fail closed: `while` and anything else this compiler does not
            // implement must not be skipped.
            other => {
                self.unsupported(format!(
                    "unsupported statement `{other}` (the Rust Nib compiler handles let, assignment, return, if, for and expression statements)"
                ));
                next_register
            }
        }
    }

    /// Compile a nested block in its own scope.
    ///
    /// Variables declared inside are dropped on exit and their registers are
    /// free again, so two sibling blocks (or a loop and what follows it) share
    /// registers instead of exhausting the 4004's thirteen.
    fn compile_scoped_block(
        &mut self,
        block: &GrammarASTNode,
        locals: &Locals,
        next_register: usize,
    ) {
        let mut inner = locals.clone();
        self.compile_block(block, &mut inner, next_register);
    }

    /// `if cond { then } [else { otherwise }]`
    ///
    /// ```text
    ///       <cond> -> c
    ///       BRANCH_Z c, if_K_else      ; condition false: skip the then-block
    ///       <then>
    ///       JUMP     if_K_end          ; (only when there is an else-block)
    ///   if_K_else:
    ///       <otherwise>
    ///   if_K_end:
    /// ```
    fn compile_if(
        &mut self,
        stmt: &GrammarASTNode,
        locals: &mut Locals,
        next_register: usize,
    ) -> usize {
        let blocks: Vec<&GrammarASTNode> = child_nodes(stmt)
            .into_iter()
            .filter(|child| child.rule_name == "block")
            .collect();
        let Some(cond) = expression_children(stmt).first().copied() else {
            self.unsupported("`if` without a condition".to_string());
            return next_register;
        };
        let Some(then_block) = blocks.first() else {
            self.unsupported("`if` without a block".to_string());
            return next_register;
        };

        let id = self.label_count;
        self.label_count += 1;
        let else_label = format!("if_{id}_else");
        let end_label = format!("if_{id}_end");

        let cond_register = self.eval(cond, locals, &NibType::Bool);
        let skip_then = if blocks.len() > 1 {
            &else_label
        } else {
            &end_label
        };
        self.emit(
            IrOp::BranchZ,
            vec![
                IrOperand::Register(cond_register),
                IrOperand::Label(skip_then.clone()),
            ],
        );
        self.compile_scoped_block(then_block, locals, next_register);
        if let Some(else_block) = blocks.get(1) {
            self.emit(IrOp::Jump, vec![IrOperand::Label(end_label.clone())]);
            self.emit_label(&else_label);
            self.compile_scoped_block(else_block, locals, next_register);
        }
        self.emit_label(&end_label);
        next_register
    }

    /// `for i: T in lo..hi { body }`, with `i` taking `lo, lo+1, ..., hi-1`.
    ///
    /// ```text
    ///       <lo> -> vI                 ; loop variable
    ///       <hi> -> vE                 ; end bound, evaluated ONCE
    ///   loop_K_start:
    ///       CMP_LT   t, vI, vE
    ///       BRANCH_Z t, loop_K_end     ; i >= hi: done (also if lo >= hi)
    ///       <body>
    ///       ADD_IMM  vI, vI, 1
    ///       JUMP     loop_K_start
    ///   loop_K_end:
    /// ```
    ///
    /// The test is a 0/1 from `CMP_LT`; it was once a value that was never 0,
    /// so the loop never ended.
    fn compile_for(
        &mut self,
        stmt: &GrammarASTNode,
        locals: &mut Locals,
        next_register: usize,
    ) -> usize {
        let (Some(name), Some(block)) = (
            first_direct_name(stmt),
            child_nodes(stmt)
                .into_iter()
                .find(|child| child.rule_name == "block"),
        ) else {
            self.unsupported("malformed `for` statement".to_string());
            return next_register;
        };
        let bounds = expression_children(stmt);
        let [lo, hi] = bounds.as_slice() else {
            self.unsupported("`for` needs a start and an end bound".to_string());
            return next_register;
        };
        let ty = declared_type(stmt).unwrap_or(NibType::U4);
        // A literal end bound that does not fit the loop variable would make the
        // variable wrap before reaching it.
        if let Some(end) = literal_value(hi) {
            if end > wrap_mask(&ty) {
                self.unsupported(format!("`for` bound {end} does not fit the loop type"));
            }
        }

        let loop_reg = next_register;
        let end_reg = next_register + 1;
        let body_base = next_register + 2;
        if end_reg > REG_MAX {
            self.unsupported("out of registers: no room for a `for` loop".to_string());
        }
        // Temporaries stay above the two loop registers.
        self.temp_base = body_base;
        self.temp_top = body_base;
        self.emit_expr_into(lo, loop_reg, locals, &ty);
        self.emit_expr_into(hi, end_reg, locals, &ty);

        let id = self.label_count;
        self.label_count += 1;
        let start_label = format!("loop_{id}_start");
        let end_label = format!("loop_{id}_end");

        self.emit_label(&start_label);
        self.temp_top = body_base;
        let flag = self.alloc_temp();
        self.emit_regs(IrOp::CmpLt, flag, loop_reg, end_reg);
        self.emit(
            IrOp::BranchZ,
            vec![
                IrOperand::Register(flag),
                IrOperand::Label(end_label.clone()),
            ],
        );

        let mut inner = locals.clone();
        inner.insert(
            name,
            Local {
                register: loop_reg,
                ty,
            },
        );
        self.compile_block(block, &mut inner, body_base);

        self.emit(
            IrOp::AddImm,
            vec![
                IrOperand::Register(loop_reg),
                IrOperand::Register(loop_reg),
                IrOperand::Immediate(1),
            ],
        );
        self.emit(IrOp::Jump, vec![IrOperand::Label(start_label)]);
        self.emit_label(&end_label);
        next_register
    }

    fn compile_let(
        &mut self,
        stmt: &GrammarASTNode,
        locals: &mut Locals,
        next_register: usize,
    ) -> usize {
        let name = first_name(stmt).unwrap_or_else(|| format!("tmp{next_register}"));
        let ty = declared_type(stmt).unwrap_or(NibType::U4);
        let register = locals
            .entry(name)
            .and_modify(|local| local.ty = ty.clone())
            .or_insert(Local {
                register: next_register,
                ty: ty.clone(),
            })
            .register;
        let next_register = next_register.max(register + 1);
        if register > REG_MAX {
            self.unsupported(format!("out of registers: variable needs v{register}"));
        }
        // The new variable's register is taken; temporaries start above it.
        self.temp_base = next_register;
        self.temp_top = next_register;
        if let Some(expr) = expression_children(stmt).first() {
            self.emit_expr_into(expr, register, locals, &ty);
        }
        next_register
    }

    /// Hand out a fresh register for an expression temporary.
    fn alloc_temp(&mut self) -> usize {
        let register = self.temp_top;
        self.temp_top += 1;
        if register > REG_MAX {
            self.unsupported("expression too complex: out of registers".to_string());
        }
        register
    }

    /// Evaluate `node` and return the register holding its value.
    ///
    /// A variable is already in a register, so it costs nothing.  Everything
    /// else (a literal, a call, an operator) is computed into a *fresh*
    /// temporary.  That is what keeps `2 +% 3` from loading both literals into
    /// the same register and computing `3 + 3`: every operand that is still
    /// needed owns a register until the operator that consumes it has run.
    fn eval(&mut self, node: &GrammarASTNode, locals: &Locals, ty: &NibType) -> usize {
        if let Some(name) = leaf_name(node) {
            if let Some(local) = locals.get(&name) {
                return local.register;
            }
        }
        let temp = self.alloc_temp();
        self.emit_expr_into(node, temp, locals, ty);
        temp
    }

    /// Compile `node` so that its value ends up in `dest`.
    ///
    /// `ty` is the type the surrounding context wants (the declared type of a
    /// `let` / assignment target / return type); it decides the width of a
    /// `+%` whose operands are all bare literals.
    ///
    /// `dest` is written only by the *last* instruction of an operator (after
    /// both operands are in registers), so it is safe for `dest` to be a
    /// variable the expression itself reads, as in `x = y - x`.
    fn emit_expr_into(
        &mut self,
        node: &GrammarASTNode,
        dest: usize,
        locals: &Locals,
        ty: &NibType,
    ) {
        let children = child_nodes(node);
        let tokens: Vec<&str> = node
            .children
            .iter()
            .filter_map(|child| match child {
                ASTNodeOrToken::Token(token) => Some(token.value.as_str()),
                _ => None,
            })
            .collect();

        if node.rule_name == "call_expr" {
            self.emit_call_expr(node, dest, locals);
            return;
        }

        // A binary operator node: operands interleaved with operator tokens.
        if matches!(
            node.rule_name.as_str(),
            "add_expr" | "cmp_expr" | "eq_expr" | "bitwise_expr" | "and_expr"
        ) && children.len() >= 2
            && !tokens.is_empty()
        {
            self.emit_binary(node, &children, &tokens, dest, locals, ty);
            return;
        }

        // Any other operator (`&&`, `||`, `&`, `|`, `^`, `<<`, `*`, `!`, `~`,
        // ...) has an operator token beside its operands.  Compiling only an
        // operand would silently drop it, so reject it.
        if matches!(
            node.rule_name.as_str(),
            "or_expr"
                | "and_expr"
                | "eq_expr"
                | "cmp_expr"
                | "add_expr"
                | "bitwise_expr"
                | "unary_expr"
                | "shift_expr"
                | "mul_expr"
        ) && !tokens.is_empty()
        {
            self.unsupported(format!(
                "unsupported operator `{}` in `{}`",
                tokens.join(" "),
                node.rule_name
            ));
            return;
        }

        // Pass-through wrappers (`expr`, `or_expr`, ..., a parenthesised
        // `primary`): exactly one operand node and no operator token.
        if children.len() == 1 && tokens.iter().all(|token| *token == "(" || *token == ")") {
            self.emit_expr_into(children[0], dest, locals, ty);
            return;
        }

        // A leaf: a literal or a known local.
        if node.rule_name == "primary" && children.is_empty() {
            if let Some(value) = literal_value(node) {
                self.emit(
                    IrOp::LoadImm,
                    vec![IrOperand::Register(dest), IrOperand::Immediate(value)],
                );
                return;
            }
            if let Some(name) = leaf_name(node) {
                if let Some(local) = locals.get(&name) {
                    self.copy_register(dest, local.register);
                    return;
                }
                self.unsupported(format!(
                    "cannot resolve name `{name}` (static / const reads are not implemented)"
                ));
                return;
            }
        }

        // Fail closed: anything else used to be walked "best effort", which
        // dropped whatever it did not understand.
        self.unsupported(format!(
            "cannot compile expression node `{}`",
            node.rule_name
        ));
    }

    /// `a op b op c ...` for `+ +% -` (add_expr), the comparisons, `&` and `&&`.
    ///
    /// Operators associate to the left, so the chain is folded one operator at
    /// a time into an accumulator; only the final step writes `dest`.
    fn emit_binary(
        &mut self,
        node: &GrammarASTNode,
        operands: &[&GrammarASTNode],
        ops: &[&str],
        dest: usize,
        locals: &Locals,
        ty: &NibType,
    ) {
        // The width of an arithmetic step: the operands' own type when a
        // variable or call names one, otherwise the context's.  Comparisons
        // do not use it.
        let op_ty = operand_type(operands, locals, &self.fn_returns).unwrap_or_else(|| ty.clone());
        let is_arith = node.rule_name == "add_expr";
        // An operand that is itself a literal in a comparison takes its width
        // from its sibling, not from the `bool` the result is bound to.
        let operand_ctx = if is_arith { ty } else { &op_ty };

        let mut acc = self.eval(operands[0], locals, operand_ctx);
        for (index, op) in ops.iter().enumerate() {
            let rhs_node = operands[index + 1];
            let last = index + 1 == ops.len();
            // Reuse the accumulator when it is already a temporary of ours.
            let target = if last {
                dest
            } else if acc >= self.temp_base {
                acc
            } else {
                self.alloc_temp()
            };
            match *op {
                "+" | "+%" => {
                    if let Some(value) = literal_value(rhs_node) {
                        self.emit(
                            IrOp::AddImm,
                            vec![
                                IrOperand::Register(target),
                                IrOperand::Register(acc),
                                IrOperand::Immediate(value),
                            ],
                        );
                    } else {
                        let rhs = self.eval(rhs_node, locals, operand_ctx);
                        self.emit_regs(IrOp::Add, target, acc, rhs);
                    }
                    if *op == "+%" {
                        // `+%` wraps at the operand type's width (`u4` 16,
                        // `u8` / `bcd` 256).
                        self.emit(
                            IrOp::AndImm,
                            vec![
                                IrOperand::Register(target),
                                IrOperand::Register(target),
                                IrOperand::Immediate(wrap_mask(&op_ty)),
                            ],
                        );
                    }
                }
                "-" => {
                    let rhs = self.eval(rhs_node, locals, operand_ctx);
                    self.emit_regs(IrOp::Sub, target, acc, rhs);
                }
                // Bitwise AND on a nibble, and `&&` on the 0/1 booleans the
                // comparisons produce.  (Not short-circuiting: both sides are
                // pure expressions.)
                "&" | "&&" => {
                    let rhs = self.eval(rhs_node, locals, operand_ctx);
                    self.emit_regs(IrOp::And, target, acc, rhs);
                }
                "==" | "!=" | "<" | ">" | "<=" | ">=" => {
                    let rhs = self.eval(rhs_node, locals, operand_ctx);
                    self.emit_comparison(op, target, acc, rhs);
                }
                other => {
                    self.unsupported(format!(
                        "unsupported operator `{other}` in `{}` (saturating `+?` is not implemented)",
                        node.rule_name
                    ));
                    return;
                }
            }
            acc = target;
        }
    }

    /// Lower one comparison to the IR's `CMP_EQ/NE/LT/GT`, each of which
    /// yields exactly 0 or 1.
    ///
    /// `<=` and `>=` are *negations* of the opposite strict comparison:
    /// `a <= b` is `!(a > b)` and `a >= b` is `!(a < b)`.  (Swapping the
    /// operands instead gives `b > a`, which is false when `a == b`.)  `!x` is
    /// `x == 0`, with the zero loaded into a temporary of its own.
    fn emit_comparison(&mut self, op: &str, dest: usize, lhs: usize, rhs: usize) {
        match op {
            "==" => self.emit_regs(IrOp::CmpEq, dest, lhs, rhs),
            "!=" => self.emit_regs(IrOp::CmpNe, dest, lhs, rhs),
            "<" => self.emit_regs(IrOp::CmpLt, dest, lhs, rhs),
            ">" => self.emit_regs(IrOp::CmpGt, dest, lhs, rhs),
            _ => {
                let strict = if op == "<=" { IrOp::CmpGt } else { IrOp::CmpLt };
                let flag = self.alloc_temp();
                let zero = self.alloc_temp();
                self.emit_regs(strict, flag, lhs, rhs);
                self.emit(
                    IrOp::LoadImm,
                    vec![IrOperand::Register(zero), IrOperand::Immediate(0)],
                );
                self.emit_regs(IrOp::CmpEq, dest, flag, zero);
            }
        }
    }

    fn emit_regs(&mut self, opcode: IrOp, dest: usize, lhs: usize, rhs: usize) {
        self.emit(
            opcode,
            vec![
                IrOperand::Register(dest),
                IrOperand::Register(lhs),
                IrOperand::Register(rhs),
            ],
        );
    }

    fn emit_call_expr(&mut self, node: &GrammarASTNode, dest: usize, locals: &Locals) {
        let Some(function_name) = first_direct_name(node) else {
            self.unsupported("call without a function name".to_string());
            return;
        };
        // NIB00 N18: Route A's compiler IR has no port operations, and the
        // lane is frozen (LANG106), so it refuses rather than emit a call to
        // a function that does not exist.
        if PortBuiltin::from_name(&function_name).is_some() {
            self.unsupported(format!(
                "target.route-a.no-ports: `{function_name}` needs port I/O, which the \
                 Route A compiler IR does not have; use `lang-aot --emit=intel4004`"
            ));
            return;
        }
        // NIB00 N17 (14a) / N12: a built-in is never a call.  There is no
        // `_fn_lo` to call, so it is inlined here or refused.
        if matches!(function_name.as_str(), "lo" | "hi" | "widen" | "digit") {
            self.emit_builtin(&function_name, node, dest, locals);
            return;
        }
        let param_types = self
            .fn_params
            .get(&function_name)
            .cloned()
            .unwrap_or_default();
        for (index, arg) in call_arguments(node).iter().enumerate() {
            let arg_ty = param_types.get(index).cloned().unwrap_or(NibType::U4);
            self.emit_expr_into(arg, REG_VAR_BASE + index, locals, &arg_ty);
        }
        self.emit(
            IrOp::Call,
            vec![IrOperand::Label(format!("_fn_{function_name}"))],
        );
        if dest != REG_RETURN {
            self.copy_register(dest, REG_RETURN);
        }
    }

    /// Inline one NIB00 N17 conversion built-in (decision 14a).
    ///
    /// ```text
    /// widen(x)  u4 -> u8    copy            (zero-extension: same integer)
    /// digit(x)  bcd -> u4   copy            (the digit 0..9 is already a u4)
    /// lo(x)     u8 -> u4    and x, 15       (x mod 16)
    /// hi(x)     u8 -> u4    REFUSED         (needs a right shift; this IR has none)
    /// ```
    ///
    /// N12 lets a target that cannot lower a built-in refuse it, which is what
    /// `hi` does here, with a clean error rather than a call to a function that
    /// does not exist.
    fn emit_builtin(&mut self, name: &str, node: &GrammarASTNode, dest: usize, locals: &Locals) {
        if name == "hi" {
            self.unsupported(
                "built-in `hi` (NIB00 N17) needs a shift, which this IR does not have".to_string(),
            );
            return;
        }
        let args = call_arguments(node);
        let [arg] = args.as_slice() else {
            self.unsupported(format!("built-in `{name}` takes exactly 1 argument"));
            return;
        };
        let param_ty = if name == "widen" {
            NibType::U4
        } else if name == "digit" {
            NibType::Bcd
        } else {
            NibType::U8
        };
        let value = self.eval(arg, locals, &param_ty);
        if name == "lo" {
            let mask = self.alloc_temp();
            self.emit(
                IrOp::LoadImm,
                vec![IrOperand::Register(mask), IrOperand::Immediate(15)],
            );
            self.emit_regs(IrOp::And, dest, value, mask);
        } else {
            self.copy_register(dest, value);
        }
    }

    fn copy_register(&mut self, dest: usize, source: usize) {
        if dest == source {
            return;
        }
        self.emit(
            IrOp::AddImm,
            vec![
                IrOperand::Register(dest),
                IrOperand::Register(source),
                IrOperand::Immediate(0),
            ],
        );
    }

    fn emit_label(&mut self, name: &str) {
        self.program.add_instruction(IrInstruction::new(
            IrOp::Label,
            vec![IrOperand::Label(name.to_string())],
            -1,
        ));
    }

    fn emit(&mut self, opcode: IrOp, operands: Vec<IrOperand>) {
        self.program
            .add_instruction(IrInstruction::new(opcode, operands, self.ids.next()));
    }
}

fn function_nodes(root: &GrammarASTNode) -> Vec<&GrammarASTNode> {
    child_nodes(root)
        .into_iter()
        .filter_map(|node| {
            if node.rule_name == "fn_decl" {
                Some(node)
            } else if node.rule_name == "top_decl" {
                child_nodes(node)
                    .into_iter()
                    .find(|inner| inner.rule_name == "fn_decl")
            } else {
                None
            }
        })
        .collect()
}

fn child_nodes(node: &GrammarASTNode) -> Vec<&GrammarASTNode> {
    node.children
        .iter()
        .filter_map(|child| match child {
            ASTNodeOrToken::Node(inner) => Some(inner),
            ASTNodeOrToken::Token(_) => None,
        })
        .collect()
}

fn expression_children(node: &GrammarASTNode) -> Vec<&GrammarASTNode> {
    child_nodes(node)
        .into_iter()
        .filter(|child| {
            matches!(
                child.rule_name.as_str(),
                "expr"
                    | "or_expr"
                    | "and_expr"
                    | "eq_expr"
                    | "cmp_expr"
                    | "add_expr"
                    | "bitwise_expr"
                    | "unary_expr"
                    | "primary"
                    | "call_expr"
            )
        })
        .collect()
}

fn first_name(node: &GrammarASTNode) -> Option<String> {
    node.children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(token) if token.effective_type_name() == "NAME" => {
            Some(token.value.clone())
        }
        ASTNodeOrToken::Node(inner) => first_name(inner),
        _ => None,
    })
}

fn first_direct_name(node: &GrammarASTNode) -> Option<String> {
    node.children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(token) if token.effective_type_name() == "NAME" => {
            Some(token.value.clone())
        }
        _ => None,
    })
}

/// The variable a node names, if the node is nothing but that name (possibly
/// wrapped in single-child expression levels or parentheses).  A node with an
/// operator, a call or a literal does not "name" anything.
fn leaf_name(node: &GrammarASTNode) -> Option<String> {
    wrapped_token(node, |kind, value| {
        (kind == "NAME").then(|| value.to_string())
    })
}

/// The value of a literal node (`5`, `0xF`, `true`, `false`, or one wrapped in
/// parentheses).  Only a node that *is* a literal counts: `(a +% 1)` merely
/// contains one.
fn literal_value(node: &GrammarASTNode) -> Option<i64> {
    wrapped_token(node, |kind, value| match kind {
        "INT_LIT" => value.parse().ok(),
        "HEX_LIT" => i64::from_str_radix(value.trim_start_matches("0x"), 16).ok(),
        _ => match value {
            "true" => Some(1),
            "false" => Some(0),
            _ => None,
        },
    })
}

/// Look through single-child expression levels and parentheses for the one
/// token the node consists of, and read it with `read(token_type, text)`.
fn wrapped_token<T>(
    node: &GrammarASTNode,
    read: impl Fn(&str, &str) -> Option<T> + Copy,
) -> Option<T> {
    if node.rule_name == "call_expr" {
        return None;
    }
    let nested = child_nodes(node);
    let mut tokens = node.children.iter().filter_map(|child| match child {
        ASTNodeOrToken::Token(token) => Some(token),
        ASTNodeOrToken::Node(_) => None,
    });
    match nested.as_slice() {
        [] => {
            let token = tokens.next()?;
            if tokens.next().is_some() {
                return None;
            }
            read(token.effective_type_name(), &token.value)
        }
        [only] => {
            if tokens.all(|token| token.value == "(" || token.value == ")") {
                wrapped_token(only, read)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn extract_params(fn_decl: &GrammarASTNode) -> Vec<(String, NibType)> {
    child_nodes(fn_decl)
        .into_iter()
        .find(|node| node.rule_name == "param_list")
        .map(|param_list| {
            child_nodes(param_list)
                .into_iter()
                .filter(|node| node.rule_name == "param")
                .filter_map(|param| {
                    Some((
                        first_name(param)?,
                        declared_type(param).unwrap_or(NibType::U4),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The type named by a node's direct `type` child (`u4`, `u8`, `bcd`, `bool`).
///
/// For a `let`, `param` or `for` that is the declared type of the binding; for
/// a `fn_decl` it is the return type (parameter types sit one level down, in
/// `param` nodes, so they are not mistaken for it).
fn declared_type(node: &GrammarASTNode) -> Option<NibType> {
    let type_node = child_nodes(node)
        .into_iter()
        .find(|child| child.rule_name == "type")?;
    match first_token_value(type_node)?.as_str() {
        "u4" => Some(NibType::U4),
        "u8" => Some(NibType::U8),
        "bcd" => Some(NibType::Bcd),
        "bool" => Some(NibType::Bool),
        _ => None,
    }
}

fn first_token_value(node: &GrammarASTNode) -> Option<String> {
    node.children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(token) => Some(token.value.clone()),
        ASTNodeOrToken::Node(inner) => first_token_value(inner),
    })
}

/// The mask `+%` applies: all ones in the type's width.
///
/// `u4` is one nibble (15).  `u8` is two nibbles (255).  `bcd` is stored as a
/// byte holding two decimal digits, so it also wraps at 255.  (A `bool` never
/// reaches `+%`; the type checker rejects it, and 15 is the safe narrow
/// default.)
fn wrap_mask(ty: &NibType) -> i64 {
    match ty {
        NibType::U8 | NibType::Bcd => 255,
        NibType::U4 | NibType::Bool | NibType::Void => 15,
    }
}

/// The type of the first operand (searching depth-first) whose type is known
/// without context: a variable, or a call to a function with a return type.
/// Bare literals have no intrinsic width and yield `None`.
fn operand_type(
    operands: &[&GrammarASTNode],
    locals: &Locals,
    fn_returns: &HashMap<String, NibType>,
) -> Option<NibType> {
    operands
        .iter()
        .find_map(|operand| node_type(operand, locals, fn_returns))
}

fn node_type(
    node: &GrammarASTNode,
    locals: &Locals,
    fn_returns: &HashMap<String, NibType>,
) -> Option<NibType> {
    if node.rule_name == "call_expr" {
        return fn_returns.get(&first_direct_name(node)?).cloned();
    }
    let nested = child_nodes(node);
    if nested.is_empty() {
        return node.children.iter().find_map(|child| match child {
            ASTNodeOrToken::Token(token) if token.effective_type_name() == "NAME" => {
                locals.get(&token.value).map(|local| local.ty.clone())
            }
            _ => None,
        });
    }
    operand_type(&nested, locals, fn_returns)
}

fn call_arguments(call_expr: &GrammarASTNode) -> Vec<&GrammarASTNode> {
    child_nodes(call_expr)
        .into_iter()
        .find(|node| node.rule_name == "arg_list")
        .map(|arg_list| expression_children(arg_list))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nib_type_checker::check_source;

    #[test]
    fn compile_source_produces_ir() {
        let typed = check_source("fn main() { let x: u4 = 5; }");
        assert!(typed.ok, "type check failed: {:?}", typed.errors);
        let result = compile_nib(typed.typed_ast, release_config());
        assert!(!result.program.instructions.is_empty());
    }

    #[test]
    fn compiles_functions_and_returns() {
        let typed = check_source("fn answer() -> u4 { return 7; } fn main() { }");
        assert!(typed.ok, "type check failed: {:?}", typed.errors);
        let result = compile_nib(typed.typed_ast, release_config());
        assert!(result.program.instructions.iter().any(|instruction| {
            instruction.opcode == IrOp::Label
                && instruction.operands == vec![IrOperand::Label("_fn_answer".to_string())]
        }));
        assert!(result
            .program
            .instructions
            .iter()
            .any(|instruction| instruction.opcode == IrOp::Ret));
    }

    fn compile(source: &str) -> Result<CompileResult, CompileError> {
        let typed = check_source(source);
        assert!(typed.ok, "type check failed: {:?}", typed.errors);
        try_compile_nib(typed.typed_ast, release_config())
    }

    /// NIB00 N18: the frozen Route A compiler IR has no ports, so it refuses
    /// with a typed reason instead of calling a function that does not exist.
    #[test]
    fn port_built_ins_are_refused_by_name() {
        for source in [
            "fn main() { port_write(0, 1); }",
            "fn main() { ram_port_write(0, 1); }",
            "fn main() { let v: u4 = port_read(0); }",
            "fn main() { port_read(0); }",
        ] {
            let error = compile(source).expect_err(source);
            assert!(
                error.message.starts_with("target.route-a.no-ports: "),
                "{source}: {error}"
            );
        }
    }

    #[test]
    fn builtins_are_inlined_and_never_called() {
        for src in [
            "fn main() -> u8 { let x: u8 = 0xAB; let a: u4 = lo(x); return 1; }",
            "fn main() -> u8 { let x: u4 = 7; let a: u8 = widen(x); return 1; }",
            "fn main() -> u8 { let x: bcd = 7; let a: u4 = digit(x); return 1; }",
            "fn main() -> u8 { let a: u4 = lo(widen(lo(0xFF))); return 1; }",
        ] {
            let result = compile(src).expect(src);
            let builtin_calls = result
                .program
                .instructions
                .iter()
                .filter(|i| {
                    i.opcode == IrOp::Call
                        && matches!(&i.operands[..], [IrOperand::Label(l)]
                            if ["lo", "hi", "widen", "digit"]
                                .iter()
                                .any(|n| l == &format!("_fn_{n}")))
                })
                .count();
            assert_eq!(builtin_calls, 0, "{src}");
        }
        let lo = ops("fn main() -> u8 { let x: u8 = 0xAB; let a: u4 = lo(x); return 1; }");
        assert!(lo.contains(&IrOp::And));
        let widen = ops("fn main() -> u8 { let x: u4 = 7; let a: u8 = widen(x); return 1; }");
        assert!(!widen.contains(&IrOp::And));
    }

    #[test]
    fn lo_masks_with_fifteen() {
        let result =
            compile("fn main() -> u8 { let x: u8 = 0xAB; let a: u4 = lo(x); return 1; }").unwrap();
        let instrs = &result.program.instructions;
        let and_at = instrs.iter().position(|i| i.opcode == IrOp::And).unwrap();
        let mask_reg = match &instrs[and_at].operands[2] {
            IrOperand::Register(r) => *r,
            other => panic!("{other:?}"),
        };
        assert!(instrs[..and_at].iter().any(|i| i.opcode == IrOp::LoadImm
            && i.operands == vec![IrOperand::Register(mask_reg), IrOperand::Immediate(15)]));
    }

    #[test]
    fn hi_is_a_clean_refusal_not_a_call_or_a_panic() {
        let error = compile("fn main() -> u8 { let x: u8 = 0xAB; let a: u4 = hi(x); return 1; }")
            .unwrap_err();
        assert!(
            error.message.contains("`hi`") && error.message.contains("shift"),
            "{error}"
        );
        // A nested use is refused too.
        assert!(compile("fn main() -> u8 { return widen(hi(0xAB)); }").is_err());
    }

    #[test]
    fn a_builtin_with_the_wrong_arity_on_an_unchecked_tree_is_an_error() {
        let typed = check_source("fn main() -> u8 { let a: u4 = lo(); return 1; }").typed_ast;
        assert!(try_compile_nib(typed, release_config()).is_err());
    }

    #[test]
    fn while_loops_are_an_error_not_dropped() {
        // NIB00 v1 refuses `while` (`nib.E25-not-in-v1`), so the checker's
        // verdict is "not ok"; the lowering's own refusal is the backstop for a
        // tree that reaches it unchecked, and is what is pinned here.
        let source = "fn main() { let x: u4 = 1; while x < 3 { x = x +% 1; } }";
        let checked = check_source(source);
        assert!(!checked.ok);
        assert!(checked.errors[0].message.starts_with("nib.E25-not-in-v1"));
        let error = try_compile_nib(checked.typed_ast, release_config()).unwrap_err();
        assert!(error.message.contains("while_stmt"), "{error}");
    }

    fn ops(source: &str) -> Vec<IrOp> {
        compile(source)
            .unwrap()
            .program
            .instructions
            .iter()
            .map(|instruction| instruction.opcode)
            .collect()
    }

    #[test]
    fn if_lowers_to_a_branch_over_the_then_block() {
        let plain = ops("fn main() { let x: u4 = 1; if x == 1 { x = 2; } }");
        assert!(plain.contains(&IrOp::CmpEq) && plain.contains(&IrOp::BranchZ));
        assert!(!plain.contains(&IrOp::Jump), "no else: no jump over it");
        let with_else = ops("fn main() { let x: u4 = 1; if x == 1 { x = 2; } else { x = 3; } }");
        assert!(with_else.contains(&IrOp::Jump));
    }

    #[test]
    fn for_lowers_to_a_counted_loop_with_a_zero_one_test() {
        let looped = ops("fn main() { let n: u4 = 0; for i: u4 in 0..3 { n = n +% 1; } }");
        let at = |op| looped.iter().position(|o| *o == op).unwrap();
        assert!(at(IrOp::CmpLt) < at(IrOp::BranchZ));
        assert!(looped.contains(&IrOp::Jump), "loops back");
    }

    #[test]
    fn a_for_bound_that_does_not_fit_the_loop_type_is_an_error() {
        // The type checker refuses it first (`nib.E01-literal-range`), so the
        // IR compiler never sees the program.
        let checked = check_source("fn main() { for i: u4 in 0..16 { } }");
        assert!(!checked.ok);
        assert!(
            checked
                .errors
                .iter()
                .any(|e| e.message.contains("nib.E01-literal-range")
                    && e.message.contains("does not fit")),
            "{:?}",
            checked.errors
        );
        assert!(compile("fn main() { for i: u8 in 0..16 { } }").is_ok());
    }

    #[test]
    fn bitwise_and_lowers_to_and() {
        let anded = ops("fn main() { let a: u4 = 12; let b: u4 = 10; let r: u4 = a & b; }");
        assert!(anded.contains(&IrOp::And));
    }

    #[test]
    fn unimplemented_operators_are_errors() {
        // (The Rust type checker's verdict is irrelevant here, so compile its
        // AST regardless.)
        for source in [
            "fn main() { let a: u4 = 1; let b: bool = true; let r: bool = !b; }",
            "fn main() { let a: u4 = 1; let r: u4 = ~a; }",
            "fn main() { let a: u4 = 1; let r: u4 = a +? 1; }",
            "fn main() { let a: u4 = 1; let r: u4 = a * 2; }",
            "fn main() { let a: u4 = 1; let r: u4 = a | 2; }",
            "fn main() { let a: u4 = 1; let r: u4 = a ^ 2; }",
            "fn main() { let a: u4 = 1; let r: u4 = a << 1; }",
            "fn main() { let a: bool = true; let b: bool = false; let r: bool = a || b; }",
        ] {
            let typed = check_source(source);
            let result = try_compile_nib(typed.typed_ast, release_config());
            assert!(result.is_err(), "{source} should be rejected");
        }
    }

    #[test]
    fn nested_literals_are_not_mistaken_for_the_operand() {
        // `(a +% 2)` contains a literal but is not one: the outer add must
        // evaluate it, not fold in the `2`.
        let result = compile("fn main() { let a: u4 = 1; let r: u4 = a +% (a +% 2); }").unwrap();
        let add_imms = result
            .program
            .instructions
            .iter()
            .filter(|i| i.opcode == IrOp::AddImm)
            .count();
        let adds = result
            .program
            .instructions
            .iter()
            .filter(|i| i.opcode == IrOp::Add)
            .count();
        assert_eq!((add_imms, adds), (1, 1));
    }

    #[test]
    fn too_many_live_registers_is_an_error() {
        let lets: String = (0..11).map(|i| format!("let v{i}: u4 = {i}; ")).collect();
        assert!(compile(&format!("fn main() {{ {lets} }}")).is_ok());
        let lets: String = (0..12).map(|i| format!("let v{i}: u4 = {i}; ")).collect();
        let error = compile(&format!("fn main() {{ {lets} }}")).unwrap_err();
        assert!(error.message.contains("out of registers"), "{error}");
    }

    #[test]
    fn supported_subset_still_compiles() {
        for source in [
            "fn main() { let a: u4 = 2 +% 3; }",
            "fn f(x: u4) -> u4 { return x +% 1; } fn main() { let a: u4 = f(2); }",
        ] {
            assert!(compile(source).is_ok(), "{source} should compile");
        }
    }

    #[test]
    #[should_panic(expected = "unsupported statement")]
    fn compile_nib_panics_instead_of_dropping() {
        let typed = check_source("fn main() { let x: u4 = 1; while x < 3 { x = x +% 1; } }");
        let _ = compile_nib(typed.typed_ast, release_config());
    }

    /// The `AND_IMM` mask the first wrapping add in `main` was lowered with.
    fn wrap_mask_of(source: &str) -> i64 {
        let result = compile(source).unwrap();
        result
            .program
            .instructions
            .iter()
            .find(|instruction| instruction.opcode == IrOp::AndImm)
            .and_then(|instruction| match instruction.operands[2] {
                IrOperand::Immediate(mask) => Some(mask),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no AND_IMM for {source}"))
    }

    #[test]
    fn wrapping_add_masks_at_the_operand_width() {
        assert_eq!(
            wrap_mask_of("fn main() { let a: u4 = 1; let r: u4 = a +% 1; }"),
            15
        );
        assert_eq!(
            wrap_mask_of("fn main() { let a: u8 = 1; let r: u8 = a +% 1; }"),
            255
        );
        // `+%` is not defined on `bcd` (NIB00 N3, `nib.E03-operator-type`), so
        // the type checker refuses what this test used to assert a mask for.
        let checked = check_source("fn main() { let a: bcd = 1; let r: bcd = a +% 1; }");
        assert!(
            checked
                .errors
                .iter()
                .any(|e| e.message.contains("nib.E03-operator-type")),
            "{:?}",
            checked.errors
        );
    }

    #[test]
    fn wrapping_add_of_literals_takes_the_context_type() {
        assert_eq!(wrap_mask_of("fn main() { let r: u8 = 200 +% 100; }"), 255);
        assert_eq!(wrap_mask_of("fn main() { let r: u4 = 2 +% 3; }"), 15);
        assert_eq!(
            wrap_mask_of("fn f() -> u8 { return 200 +% 100; } fn main() { }"),
            255
        );
    }

    #[test]
    fn wrapping_add_uses_parameter_and_call_types() {
        assert_eq!(
            wrap_mask_of("fn f(x: u8) -> u8 { return x +% 1; } fn main() { }"),
            255
        );
        assert_eq!(
            wrap_mask_of("fn g() -> u8 { return 1; } fn main() { let r: u8 = g() +% 1; }"),
            255
        );
    }
}

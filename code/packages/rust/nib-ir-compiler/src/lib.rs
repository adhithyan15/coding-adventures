use std::collections::HashMap;

use compiler_ir::{IdGenerator, IrInstruction, IrOp, IrOperand, IrProgram};
use nib_type_checker::{NibType, TypedAst};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

const REG_RETURN: usize = 1;
const REG_VAR_BASE: usize = 2;
/// Highest virtual register the 4004 back end maps (R12); the right-hand
/// operand of a binary `+` is evaluated here.  (R13-R15 are back-end scratch.)
const REG_SCRATCH: usize = 12;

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
/// This compiler handles straight-line code over `u4`, `u8` and `bcd`: `let`, assignment, `return`,
/// calls, literals, names and `+` / `+%`.  It used to *skip* everything else
/// (`if`, `for`, `&`, comparisons, `-`, ...) and carry on, so a program using
/// them compiled to code that quietly did something else.  Anything it does
/// not handle is now reported here instead.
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

        match stmt.rule_name.as_str() {
            "let_stmt" => self.compile_let(stmt, locals, next_register),
            "assign_stmt" => {
                if let Some(name) = first_name(stmt) {
                    if let Some(local) = locals.get(&name).cloned() {
                        if let Some(expr) = expression_children(stmt).first() {
                            self.emit_expr_into(expr, local.register, locals, &local.ty);
                        }
                    }
                }
                next_register
            }
            "return_stmt" => {
                if let Some(expr) = expression_children(stmt).first() {
                    let ty = self.return_ty.clone();
                    self.emit_expr_into(expr, REG_RETURN, locals, &ty);
                }
                next_register
            }
            "expr_stmt" => {
                if let Some(expr) = expression_children(stmt).first() {
                    self.emit_expr_into(expr, REG_RETURN, locals, &NibType::U4);
                }
                next_register
            }
            // Fail closed: `if`, `for` and anything else this compiler does not
            // implement must not be skipped.
            other => {
                self.unsupported(format!(
                    "unsupported statement `{other}` (the Rust Nib compiler only handles let, assignment, return and expression statements)"
                ));
                next_register
            }
        }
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
        if let Some(expr) = expression_children(stmt).first() {
            self.emit_expr_into(expr, register, locals, &ty);
        }
        next_register.max(register + 1)
    }

    fn emit_expr_into(
        &mut self,
        node: &GrammarASTNode,
        dest: usize,
        locals: &Locals,
        ty: &NibType,
    ) {
        let children = child_nodes(node);
        let tokens: Vec<String> = node
            .children
            .iter()
            .filter_map(|child| match child {
                ASTNodeOrToken::Token(token) => Some(token.value.clone()),
                _ => None,
            })
            .collect();

        // A binary / unary operator node (`&`, `&&`, `||`, `==`, `<`, `<<`, `*`,
        // `!`, ...) has an operator token beside its operands.  Compiling only
        // an operand would silently drop the operator, so reject it.
        if matches!(
            node.rule_name.as_str(),
            "or_expr"
                | "and_expr"
                | "eq_expr"
                | "cmp_expr"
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

        if node.rule_name == "call_expr" {
            self.emit_call_expr(node, dest, locals);
            return;
        }

        if node.rule_name == "add_expr" && children.len() >= 2 {
            // Only a single `a + b` / `a +% b` is implemented.  A chain would
            // drop every operand after the second, and `-` / `+?` would be
            // compiled as a wrapping add.
            if children.len() > 2 || tokens.iter().any(|op| op != "+" && op != "+%") {
                self.unsupported(format!(
                    "unsupported arithmetic `{}` (only a single `+` or `+%` is implemented)",
                    tokens.join(" ")
                ));
                return;
            }
            self.emit_expr_into(children[0], dest, locals, ty);
            let rhs_register = if let Some(value) = parse_literal(children[1]) {
                self.emit(
                    IrOp::AddImm,
                    vec![
                        IrOperand::Register(dest),
                        IrOperand::Register(dest),
                        IrOperand::Immediate(value),
                    ],
                );
                None
            } else {
                let scratch = REG_SCRATCH;
                self.emit_expr_into(children[1], scratch, locals, ty);
                Some(scratch)
            };
            if let Some(rhs) = rhs_register {
                self.emit(
                    IrOp::Add,
                    vec![
                        IrOperand::Register(dest),
                        IrOperand::Register(dest),
                        IrOperand::Register(rhs),
                    ],
                );
            }
            // `+%` wraps at the width of its operands: `u4` at 16, `u8` and
            // `bcd` (a byte holding two decimal digits) at 256.  Operands
            // that name a variable know their type; two bare literals take the
            // type the surrounding context (`let`, assignment, `return`) wants.
            let op_ty =
                operand_type(&children, locals, &self.fn_returns).unwrap_or_else(|| ty.clone());
            self.emit(
                IrOp::AndImm,
                vec![
                    IrOperand::Register(dest),
                    IrOperand::Register(dest),
                    IrOperand::Immediate(wrap_mask(&op_ty)),
                ],
            );
            return;
        }

        // Pass-through wrappers (`expr`, `or_expr`, ..., a parenthesised
        // `primary`): exactly one operand node and no operator token.
        if children.len() == 1 && tokens.iter().all(|token| token == "(" || token == ")") {
            self.emit_expr_into(children[0], dest, locals, ty);
            return;
        }

        // A leaf: a literal or a known local.
        if node.rule_name == "primary" && children.is_empty() {
            if let Some(value) = parse_literal(node) {
                self.emit(
                    IrOp::LoadImm,
                    vec![IrOperand::Register(dest), IrOperand::Immediate(value)],
                );
                return;
            }
            if let Some(name) = lookup_name(node) {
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

    fn emit_call_expr(&mut self, node: &GrammarASTNode, dest: usize, locals: &Locals) {
        let Some(function_name) = first_direct_name(node) else {
            self.unsupported("call without a function name".to_string());
            return;
        };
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

fn lookup_name(node: &GrammarASTNode) -> Option<String> {
    node.children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(token) if token.effective_type_name() == "NAME" => {
            Some(token.value.clone())
        }
        ASTNodeOrToken::Node(inner) => lookup_name(inner),
        _ => None,
    })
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

fn parse_literal(node: &GrammarASTNode) -> Option<i64> {
    if node.rule_name == "call_expr" {
        return None;
    }
    node.children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(token) if token.effective_type_name() == "INT_LIT" => {
            token.value.parse().ok()
        }
        ASTNodeOrToken::Token(token) if token.effective_type_name() == "HEX_LIT" => {
            i64::from_str_radix(token.value.trim_start_matches("0x"), 16).ok()
        }
        ASTNodeOrToken::Node(inner) => parse_literal(inner),
        _ => None,
    })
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
        let typed = check_source("fn answer() -> u4 { return 7; }");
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

    #[test]
    fn if_statements_are_an_error_not_dropped() {
        let error = compile("fn main() { let x: u4 = 1; if x == 1 { x = 2; } }").unwrap_err();
        assert!(error.message.contains("if_stmt"), "{error}");
    }

    #[test]
    fn for_loops_are_an_error_not_dropped() {
        let error =
            compile("fn main() { let n: u4 = 0; for i: u4 in 0..3 { n = n +% 1; } }").unwrap_err();
        assert!(error.message.contains("for_stmt"), "{error}");
    }

    #[test]
    fn bitwise_and_is_an_error_not_dropped() {
        let error = compile("fn main() { let a: u4 = 12; let b: u4 = 10; let r: u4 = a & b; }")
            .unwrap_err();
        assert!(error.message.contains('&'), "{error}");
    }

    #[test]
    fn other_operators_are_errors() {
        // (The Rust type checker mis-types some comparison results; the
        // checker's verdict is irrelevant here, so compile its AST regardless.)
        for source in [
            "fn main() { let a: u4 = 1; let b: u4 = 2; let r: bool = a == b; }",
            "fn main() { let a: u4 = 1; let b: u4 = 2; let r: bool = a < b; }",
            "fn main() { let a: u4 = 1; let b: bool = true; let r: bool = !b; }",
            "fn main() { let a: u4 = 1; let r: u4 = a - 1; }",
            "fn main() { let a: u4 = 1; let r: u4 = ~a; }",
            "fn main() { let a: u4 = 1; let r: u4 = a +? 1; }",
            "fn main() { let a: u4 = 1; let r: u4 = a +% 1 +% 2; }",
        ] {
            let typed = check_source(source);
            let result = try_compile_nib(typed.typed_ast, release_config());
            assert!(result.is_err(), "{source} should be rejected");
        }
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
        let typed = check_source("fn main() { let x: u4 = 1; if x == 1 { x = 2; } }");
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
        assert_eq!(
            wrap_mask_of("fn main() { let a: bcd = 1; let r: bcd = a +% 1; }"),
            255
        );
    }

    #[test]
    fn wrapping_add_of_literals_takes_the_context_type() {
        assert_eq!(wrap_mask_of("fn main() { let r: u8 = 200 +% 100; }"), 255);
        assert_eq!(wrap_mask_of("fn main() { let r: u4 = 2 +% 3; }"), 15);
        assert_eq!(wrap_mask_of("fn f() -> u8 { return 200 +% 100; }"), 255);
    }

    #[test]
    fn wrapping_add_uses_parameter_and_call_types() {
        assert_eq!(wrap_mask_of("fn f(x: u8) -> u8 { return x +% 1; }"), 255);
        assert_eq!(
            wrap_mask_of("fn g() -> u8 { return 1; } fn main() { let r: u8 = g() +% 1; }"),
            255
        );
    }
}

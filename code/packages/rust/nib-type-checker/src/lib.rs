use std::collections::{HashMap, HashSet};

use coding_adventures_nib_lexer::try_tokenize_nib;
use coding_adventures_nib_parser::parse_nib_tokens;
use lexer::token::Token;
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};
use type_checker_protocol::{TypeCheckResult, TypeErrorDiagnostic};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NibType {
    U4,
    U8,
    Bcd,
    Bool,
    Void,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedAst {
    pub root: GrammarASTNode,
    pub types: HashMap<usize, NibType>,
}

/// Check Nib source text: lex, scan for the forms NIB00 v1 excludes, parse,
/// then type-check.  Every failure is a clean diagnostic, never a panic.
///
/// The order is the order NIB00 N13 gives for the three refusal families that
/// compete over a token stream:
///
/// 1. a **lexical** error (a stray character, a bad byte) is
///    `nib.E26-syntax` and wins over everything;
/// 2. a program that parses goes to [`check`], whose first act is the closed
///    `nib.E25-not-in-v1` scan of the tree;
/// 3. a program that does not parse is scanned for E25 on its token stream
///    first, so E25 wins over a *syntax* error (`return 2 *;` is E25, not
///    E26); any other syntax error is `nib.E26-syntax`.
pub fn check_source(source: &str) -> TypeCheckResult<TypedAst> {
    let refusal = |message: String, line: usize, column: usize| TypeCheckResult {
        typed_ast: TypedAst {
            root: GrammarASTNode {
                rule_name: "program".to_string(),
                children: vec![],
                start_line: None,
                start_column: None,
                end_line: None,
                end_column: None,
            },
            types: HashMap::new(),
        },
        errors: vec![TypeErrorDiagnostic {
            message,
            line,
            column,
        }],
        ok: false,
    };
    let tokens = match try_tokenize_nib(source) {
        Ok(tokens) => tokens,
        Err(err) => {
            return refusal(
                format!("{E26}: lexical error: {}", err.message),
                err.line,
                err.column,
            )
        }
    };
    // A program that parses is scanned for E25 on its tree (inside `check`),
    // which keeps the full typed tree for the caller.  Only a program that
    // does NOT parse needs the token scan: `return 2 *;` is E25, not E26.
    let scan = tokens.clone();
    match parse_nib_tokens(tokens) {
        Ok(ast) => check(ast),
        Err(err) => match first_not_in_v1_token(&scan) {
            Some((what, token)) => refusal(
                format!("{E25}: {what} is not in Nib v1"),
                token.line,
                token.column,
            ),
            None => {
                // NIB00 E27: the parser's own nesting guard is the
                // "implementation limit" refusal, not a syntax error.
                // `return ((((...0...))));` a million deep must be the
                // correct answer or `nib.E27-limit`.  The parser marks that
                // refusal with a structured flag, so the id never depends on
                // the wording of its message.
                let id = if err.is_depth_exceeded() { E27 } else { E26 };
                refusal(format!("{id}: {err}"), err.token.line, err.token.column)
            }
        },
    }
}

/// NIB00 N13, decided on the token stream.  The E25 list is closed; it is
/// exactly these three things and nothing else:
///
/// 1. the keyword `while` at the start of a statement (the previous token is
///    `{`, `;` or `}`, at brace depth 1 or more): `{ while n < 3 { } }`;
/// 2. any `*`, `/` or `%` token (there are no block comments, so `/* x */` is
///    `/` then `*`): `return 2 * 3;`;
/// 3. the token `let`, then the name `mut`, then another name:
///    `let mut n: u8 = 0;` (but `let mut: u8 = 1;` is valid Nib).
///
/// `while` anywhere else (`let while: u8 = 1;`) is not E25: it is a reserved
/// word and a syntax error, E26.
fn first_not_in_v1_token(tokens: &[Token]) -> Option<(&'static str, &Token)> {
    let mut depth: i64 = 0;
    for (i, token) in tokens.iter().enumerate() {
        let kind = token.effective_type_name();
        match token.value.as_str() {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ => {}
        }
        if matches!(kind, "STAR" | "SLASH" | "PERCENT") {
            return Some(("the operator `*`, `/` or `%`", token));
        }
        if token.value == "while" && depth >= 1 {
            let at_statement_start =
                i > 0 && matches!(tokens[i - 1].value.as_str(), "{" | ";" | "}");
            if at_statement_start {
                return Some(("`while`", token));
            }
        }
        if token.value == "let" {
            let is_name = |t: Option<&Token>, text: Option<&str>| {
                t.is_some_and(|t| {
                    t.effective_type_name() == "NAME" && text.is_none_or(|x| t.value == x)
                })
            };
            if is_name(tokens.get(i + 1), Some("mut")) && is_name(tokens.get(i + 2), None) {
                return Some(("`let mut`", token));
            }
        }
    }
    None
}

pub fn check(root: GrammarASTNode) -> TypeCheckResult<TypedAst> {
    let mut checker = Checker {
        errors: Vec::new(),
        types: HashMap::new(),
        consts: HashMap::new(),
        statics: HashMap::new(),
        fns: HashMap::new(),
        kinds: HashMap::new(),
        scopes: Vec::new(),
    };
    checker.check_program(&root);
    let ok = checker.errors.is_empty();
    TypeCheckResult {
        typed_ast: TypedAst {
            root,
            types: checker.types,
        },
        errors: checker.errors,
        ok,
    }
}

struct Checker {
    errors: Vec<TypeErrorDiagnostic>,
    types: HashMap<usize, NibType>,
    consts: HashMap<String, NibType>,
    statics: HashMap<String, NibType>,
    /// Declared signatures of the module's functions: name -> (parameter
    /// types, return type).  A call expression takes the callee's declared
    /// return type, and each argument is checked against its parameter type
    /// as the expected width.  Without this a call had NO type, so the
    /// arithmetic around it (`a() - b()`) fell back to the unmasked `i64`
    /// hint and a u8 subtraction going below zero produced -10 instead of
    /// 246 (#21502).
    fns: HashMap<String, (Vec<NibType>, Option<NibType>)>,
    /// The locals currently in scope and what kind each is.  A name absent
    /// here is a global (`const` or `static`) or unknown.  NIB00 N7: a `const`
    /// cannot be assigned (E13) and a `for` variable cannot be assigned (E14),
    /// but a local that *hides* a `const` is an ordinary assignable local.
    kinds: HashMap<String, LocalKind>,
    /// The block scopes being walked, innermost last.  NIB00 N7: the same name
    /// twice in one scope is `nib.E12-duplicate-local`, while an inner block
    /// may hide an outer name (shadowing across scopes is allowed).
    scopes: Vec<Scope>,
}

/// What kind of local a name is (NIB00 N7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LocalKind {
    /// A `let` or a parameter: assignable.
    Var,
    /// A `for` variable: read-only (E14).
    Loop,
}

/// One block scope: the names it declared, and what each one hid, so leaving
/// the block restores the outer meaning of the name.
#[derive(Default)]
struct Scope {
    names: HashSet<String>,
    hidden: Vec<(String, Option<LocalKind>)>,
}

impl Checker {
    fn check_program(&mut self, root: &GrammarASTNode) {
        // Each phase is a family of NIB00 rules.  Only the FIRST refusal is
        // kept.  A duplicate global name ends the check at once: the names
        // are ambiguous, so what follows would only be consequences, and a
        // flood of duplicates must not cost a body check each.
        //
        // E25 does NOT stop the walk: it is the first refusal, so it is the
        // one reported, but the typing pass still runs so the caller gets a
        // fully typed tree (the IR lowering's own backstop for `*` and
        // `while` is tested against it).
        self.refuse_not_in_v1(root);
        self.collect_function_signatures(root);
        self.collect_const_declarations(root);
        self.collect_static_declarations(root);
        if self.refuse_duplicate_globals(root) {
            return;
        }
        self.check_entry_point(root);
        self.check_static_ram(root);
        // N17 (14b): E28 is a property of the tree's shape, so it is decided
        // before any typing, after the program-level refusals above (the same
        // slot nib-semantics gives it).
        // N15: a reserved word used as a name is a *syntax* error in the
        // oracle, decided before every other rule, so it is scanned for first.
        self.refuse_reserved_names(root);
        self.refuse_mixed_precedence(root);
        self.check_global_initializers(root);
        for decl in child_nodes(root) {
            if let Some(fn_decl) = fn_decl_node(decl) {
                self.check_function(fn_decl);
            }
        }
    }

    /// NIB00 N15: `break continue u4 u8 bcd bool` used as a name anywhere
    /// (a declaration, a parameter, a use, a call) is `nib.E26-syntax`.  The
    /// lexer hands them over as NAME tokens; the `type` rule's own keywords are
    /// skipped.  Run before E28 so `let bool: u4 = lo(1 + 2 & 3);` is E26, as in
    /// nib-semantics, where it is a parse error.
    fn refuse_reserved_names(&mut self, root: &GrammarASTNode) {
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if node.rule_name == "type" {
                continue;
            }
            for child in &node.children {
                if let ASTNodeOrToken::Token(t) = child {
                    if t.effective_type_name() == "NAME" && is_reserved_name(&t.value) {
                        self.error(format!("{E26}: `{}` is a reserved word", t.value), node);
                        return;
                    }
                }
            }
            stack.extend(child_nodes(node).into_iter().rev());
        }
    }

    /// NIB00 N17 (14b): `nib.E28-mixed-precedence`.
    ///
    /// A chain of the additive, shift or bitwise level is refused when one of
    /// its operands is an *unparenthesised* operator of a *different* one of
    /// the three levels.  Nib's bitwise operators bind tighter than `+`
    /// (unlike C), so `a + b & c` is `a + (b & c)`, which most readers
    /// misread; the refusal costs one pair of parentheses.
    ///
    /// ```text
    /// a + b & c        // E28: bitwise operand of +
    /// a << 1 + b       // E28: shift operand of +
    /// (a + b) & c      // accepted: the operand is parenthesised
    /// a & b | c        // accepted: one level, left-associative
    /// ~a & b           // accepted: `~` is not a binary level
    /// a + b < c & d    // accepted: `<` is the parent of both, not one of the three
    /// ```
    ///
    /// The whole tree is walked (dead code, initialisers and `for` bounds
    /// included), with an explicit stack so a deep tree cannot overflow it.
    fn refuse_mixed_precedence(&mut self, root: &GrammarASTNode) {
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            // A chain node with no operator token is a pure wrapper (the
            // grammar nests one rule per level); only a real operator counts.
            let has_operator = node
                .children
                .iter()
                .any(|c| matches!(c, ASTNodeOrToken::Token(_)));
            if let Some(level) = mixable_level(&node.rule_name).filter(|_| has_operator) {
                if child_nodes(node)
                    .into_iter()
                    .any(|operand| operand_level(operand).is_some_and(|l| l != level))
                {
                    self.error(
                        format!(
                            "{E28}: operators of the additive, shift and bitwise levels \
                             cannot be mixed without parentheses"
                        ),
                        node,
                    );
                    return;
                }
            }
            // Reverse so the first child is popped first: the first violation
            // in source order is the one reported.
            stack.extend(child_nodes(node).into_iter().rev());
        }
    }

    /// NIB00 N13 on the syntax tree, for callers that parsed the source
    /// themselves ([`check_source`] already scanned the token stream): a
    /// `while` statement, or a `*`, `/` or `%` operator, is
    /// `nib.E25-not-in-v1`.
    ///
    /// ```text
    /// while n < 3 { n = n + 1; }     // E25
    /// return 2 * 3;                  // E25
    /// ```
    fn refuse_not_in_v1(&mut self, node: &GrammarASTNode) {
        if !self.errors.is_empty() {
            return;
        }
        if node.rule_name == "while_stmt" {
            self.error(format!("{E25}: `while` is not in Nib v1"), node);
            return;
        }
        if node.rule_name == "mul_expr"
            && node.children.iter().any(|c| match c {
                ASTNodeOrToken::Token(t) => {
                    matches!(t.effective_type_name(), "STAR" | "SLASH" | "PERCENT")
                }
                ASTNodeOrToken::Node(_) => false,
            })
        {
            self.error(
                format!("{E25}: the operator `*`, `/` or `%` is not in Nib v1"),
                node,
            );
            return;
        }
        for child in child_nodes(node) {
            self.refuse_not_in_v1(child);
        }
    }

    /// NIB00 N7 "global namespace": every `fn`, `const` and `static` name lives
    /// in one namespace, and two declarations of one name, of any kinds, are
    /// `nib.E11-duplicate-global`.  (This covers two `main`s, N11.)
    ///
    /// ```text
    /// fn f() { }  fn f() { }                 // E11
    /// const A: u8 = 1;  static A: u8 = 2;    // E11
    /// ```
    ///
    /// One hash-set pass, so 20,000 copies of one function are refused after
    /// the second declaration without any quadratic work.
    fn refuse_duplicate_globals(&mut self, root: &GrammarASTNode) -> bool {
        let mut seen: HashSet<String> = HashSet::new();
        for decl in child_nodes(root) {
            let node = fn_decl_node(decl)
                .or_else(|| const_decl_node(decl))
                .or_else(|| static_decl_node(decl));
            let Some(node) = node else { continue };
            let Some(name) = first_name(node) else {
                continue;
            };
            // N17 (14a): the four built-ins occupy the global function
            // namespace, so a `fn`, `const` or `static` named like one is a
            // duplicate of a declaration that is "already there".
            if is_builtin_name(&name) {
                self.error(
                    format!("{E11}: `{name}` is a built-in function and cannot be declared"),
                    node,
                );
                return true;
            }
            if !seen.insert(name.clone()) {
                self.error(format!("{E11}: `{name}` is declared more than once"), node);
                return true;
            }
        }
        false
    }

    /// NIB00 N11: a program declares exactly one `main` (none is
    /// `nib.E20-no-main`, which covers the empty program) and `main` takes no
    /// parameters (`nib.E21-main-signature`).  Two `main`s were already E11.
    fn check_entry_point(&mut self, root: &GrammarASTNode) {
        let main = child_nodes(root)
            .into_iter()
            .filter_map(fn_decl_node)
            .find(|f| first_name(f).as_deref() == Some("main"));
        match main {
            None => self.error(format!("{E20}: the program has no `main`"), root),
            Some(main) => {
                if child_nodes(main)
                    .iter()
                    .any(|c| c.rule_name == "param_list")
                {
                    self.error(format!("{E21}: `main` takes no parameters"), main);
                }
            }
        }
    }

    /// NIB00 N12 and invariant 2: statics may total at most 256 nibbles
    /// (128 bytes), counted `u4` 1, `u8` 2, `bcd` 1, `bool` 1; more is
    /// `nib.E17-static-ram`.  (The earlier 160-byte figure is withdrawn: it
    /// counted the status characters, which are not general storage.)
    ///
    /// ```text
    /// static s0: u8 = 0;  ...  static s128: u8 = 0;   // 258 nibbles: E17
    /// ```
    fn check_static_ram(&mut self, root: &GrammarASTNode) {
        let mut nibbles: usize = 0;
        for decl in child_nodes(root) {
            let Some(static_decl) = static_decl_node(decl) else {
                continue;
            };
            let ty = child_nodes(static_decl)
                .into_iter()
                .find(|node| node.rule_name == "type")
                .and_then(parse_type);
            nibbles += match ty {
                Some(NibType::U8) => 2,
                _ => 1,
            };
            if nibbles > STATIC_RAM_NIBBLES {
                self.error(
                    format!(
                        "{E17}: statics need more than {STATIC_RAM_NIBBLES} nibbles \
                         ({} bytes) of RAM",
                        STATIC_RAM_NIBBLES / 2
                    ),
                    static_decl,
                );
                return;
            }
        }
    }

    fn collect_function_signatures(&mut self, root: &GrammarASTNode) {
        for decl in child_nodes(root) {
            let Some(fn_decl) = fn_decl_node(decl) else {
                continue;
            };
            let Some(name) = first_name(fn_decl) else {
                continue;
            };
            // NIB00 N15: a reserved word is no function name, even for a
            // function nothing calls (a call site is refused separately).
            self.refuse_reserved_declaration(&name, fn_decl);
            let params = extract_params(fn_decl)
                .into_iter()
                .map(|(_, ty)| ty)
                .collect();
            let ret = child_nodes(fn_decl)
                .into_iter()
                .find(|node| node.rule_name == "type")
                .and_then(parse_type);
            self.fns.insert(name, (params, ret));
        }
    }

    fn collect_const_declarations(&mut self, root: &GrammarASTNode) {
        for decl in child_nodes(root) {
            let Some(const_decl) = const_decl_node(decl) else {
                continue;
            };
            let name = first_name(const_decl).unwrap_or_else(|| "<unknown>".to_string());
            self.refuse_reserved_declaration(&name, const_decl);
            let declared = child_nodes(const_decl)
                .into_iter()
                .find(|node| node.rule_name == "type")
                .and_then(parse_type)
                .unwrap_or(NibType::U4);
            self.consts.insert(name, declared);
        }
    }

    fn collect_static_declarations(&mut self, root: &GrammarASTNode) {
        for decl in child_nodes(root) {
            let Some(static_decl) = static_decl_node(decl) else {
                continue;
            };
            let name = first_name(static_decl).unwrap_or_else(|| "<unknown>".to_string());
            self.refuse_reserved_declaration(&name, static_decl);
            let declared = child_nodes(static_decl)
                .into_iter()
                .find(|node| node.rule_name == "type")
                .and_then(parse_type)
                .unwrap_or(NibType::U4);
            self.statics.insert(name, declared);
        }
    }

    /// Check every `const` and `static` initialiser in DECLARATION ORDER
    /// (NIB00 N9: an initialiser may use only `const`s declared *earlier in the
    /// file*, so the order is part of the meaning).  `earlier` is the table of
    /// those consts: it grows as the walk passes each `const`.
    fn check_global_initializers(&mut self, root: &GrammarASTNode) {
        let mut earlier: HashMap<String, NibType> = HashMap::new();
        for decl in child_nodes(root) {
            if let Some(const_decl) = const_decl_node(decl) {
                self.check_global_initializer(const_decl, "const", &earlier);
                let name = first_name(const_decl).unwrap_or_default();
                if let Some(ty) = self.consts.get(&name) {
                    earlier.insert(name, ty.clone());
                }
            } else if let Some(static_decl) = static_decl_node(decl) {
                self.check_global_initializer(static_decl, "static", &earlier);
            }
        }
    }

    /// A `const` / `static` initialiser.  Two stages, in this order:
    ///
    /// 1. **Is it a constant expression?** (N9)  Walk it left to right.  Any
    ///    call is `nib.E24-nonconst-init` *whatever the callee* (`main()`,
    ///    `nosuch()`, a void function, a call with the wrong arity: never E22,
    ///    E10, E23 or E07).  A name that resolves to no global at all is
    ///    `nib.E09-unknown-name`; a name that is a `static`, or a `const` not
    ///    yet declared, is E24.  The first violation in source order wins.
    /// 2. **Does it have the declared type?** (E02, E01, ...) -- only for an
    ///    initialiser that passed stage 1, typed against the declared type
    ///    with the earlier consts as the whole environment.
    fn check_global_initializer(
        &mut self,
        decl: &GrammarASTNode,
        kind: &str,
        earlier: &HashMap<String, NibType>,
    ) {
        let name = first_name(decl).unwrap_or_default();
        let declared = child_nodes(decl)
            .into_iter()
            .find(|node| node.rule_name == "type")
            .and_then(parse_type)
            .unwrap_or(NibType::U4);
        let Some(expr) = child_nodes(decl)
            .into_iter()
            .find(|node| node.rule_name == "expr")
        else {
            return;
        };
        if self.scan_initializer(expr, earlier) {
            return;
        }
        self.infer_expr(
            expr,
            earlier,
            Want::Value(declared, E02, format!("{kind} `{name}`")),
        );
    }

    /// Stage 1 of [`check_global_initializer`](Self::check_global_initializer).
    /// Returns true if a refusal was reported.
    fn scan_initializer(
        &mut self,
        node: &GrammarASTNode,
        earlier: &HashMap<String, NibType>,
    ) -> bool {
        if node.rule_name == "call_expr" {
            self.error(
                format!("{E24}: a call cannot appear in a const or static initialiser"),
                node,
            );
            return true;
        }
        if node.rule_name == "primary" {
            let name = node.children.iter().find_map(|c| match c {
                ASTNodeOrToken::Token(t) if t.effective_type_name() == "NAME" => {
                    Some(t.value.clone())
                }
                _ => None,
            });
            if let Some(name) = name {
                if is_reserved_name(&name) {
                    self.error(format!("{E26}: `{name}` is a reserved word"), node);
                    return true;
                }
                if earlier.contains_key(&name) {
                    return false;
                }
                if self.consts.contains_key(&name) || self.statics.contains_key(&name) {
                    self.error(
                        format!("{E24}: `{name}` is not a const declared earlier"),
                        node,
                    );
                } else {
                    self.error(format!("{E09}: unknown name `{name}`"), node);
                }
                return true;
            }
        }
        child_nodes(node)
            .into_iter()
            .any(|child| self.scan_initializer(child, earlier))
    }

    fn check_function(&mut self, fn_decl: &GrammarASTNode) {
        let mut env = self.consts.clone();
        env.extend(self.statics.clone());
        // NIB00 N7: parameters live in the function's outermost block scope,
        // the same scope as the body's top-level `let`s.
        self.push_scope();
        // Seed the env with the parameters' declared types so their uses type.
        for (name, ty) in extract_params(fn_decl) {
            self.reject_function_name_local(&name, fn_decl);
            self.declare_local(&name, LocalKind::Var, fn_decl);
            env.insert(name, ty);
        }
        // The declared return type is the context for every `return <expr>`.
        let ret_ty = child_nodes(fn_decl)
            .into_iter()
            .find(|node| node.rule_name == "type")
            .and_then(parse_type);
        if let Some(block) = child_nodes(fn_decl)
            .into_iter()
            .find(|node| node.rule_name == "block")
        {
            self.check_block(block, &mut env, ret_ty.as_ref());
            // NIB00 N10 "missing return": a function with a return type must
            // return on every path.
            //
            //     fn f(a: u8) -> u8 { if a > 1 { return 1; } }   // E06
            if ret_ty.is_some() && !block_definitely_returns(block) {
                self.error(
                    format!(
                        "{E06}: `{}` does not return a value on every path",
                        first_name(fn_decl).unwrap_or_default()
                    ),
                    fn_decl,
                );
            }
        }
        self.pop_scope();
    }

    /// Open a block scope (NIB00 N7).
    fn push_scope(&mut self) {
        self.scopes.push(Scope::default());
    }

    /// Close the innermost block scope and give back every name it hid.
    fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            for (name, previous) in scope.hidden.into_iter().rev() {
                match previous {
                    Some(kind) => self.kinds.insert(name, kind),
                    None => self.kinds.remove(&name),
                };
            }
        }
    }

    /// Declare a local in the innermost scope.  The same name twice in one
    /// scope is `nib.E12-duplicate-local` (N7): two `let`s, a `let` named like
    /// a parameter, two parameters, or a `let` in a `for` body named like the
    /// `for` variable.  A name in an *outer* scope is merely hidden.
    fn declare_local(&mut self, name: &str, kind: LocalKind, node: &GrammarASTNode) {
        let fresh = self
            .scopes
            .last_mut()
            .is_none_or(|scope| scope.names.insert(name.to_string()));
        if !fresh {
            self.error(
                format!("{E12}: `{name}` is already declared in this scope"),
                node,
            );
            return;
        }
        let previous = self.kinds.insert(name.to_string(), kind);
        if let Some(scope) = self.scopes.last_mut() {
            scope.hidden.push((name.to_string(), previous));
        }
    }

    /// NIB00 E12: a local (parameter, `let`, loop variable) may not take the
    /// name of a function.  Without this refusal `let f: u4 = 3; f(200)` would
    /// be accepted although the name now means two things.
    fn reject_function_name_local(&mut self, name: &str, node: &GrammarASTNode) {
        if is_reserved_name(name) {
            self.error(format!("{E26}: `{name}` is a reserved word"), node);
            return;
        }
        // N17 (14a): the built-ins are functions of the same namespace.
        if self.fns.contains_key(name) || is_builtin_name(name) {
            self.error(
                format!("{E12}: local `{name}` shadows the function `{name}`"),
                node,
            );
        }
    }

    fn check_block(
        &mut self,
        block: &GrammarASTNode,
        env: &mut HashMap<String, NibType>,
        ret_ty: Option<&NibType>,
    ) {
        for stmt in child_nodes(block) {
            self.check_stmt(stmt, env, ret_ty);
        }
    }

    fn check_stmt(
        &mut self,
        stmt: &GrammarASTNode,
        env: &mut HashMap<String, NibType>,
        ret_ty: Option<&NibType>,
    ) {
        if stmt.rule_name == "stmt" {
            if let Some(inner) = child_nodes(stmt).first() {
                self.check_stmt(inner, env, ret_ty);
            }
            return;
        }
        match stmt.rule_name.as_str() {
            "let_stmt" => {
                let name = first_name(stmt).unwrap_or_else(|| "<unknown>".to_string());
                // N15: a reserved word is a syntax error and wins; the clash
                // with a function name is decided AFTER the initialiser, as
                // nib-semantics does (the name is declared at the END of its
                // own statement, N7), so `let hi: u4 = x >> 4;` with `x: u8`
                // is E02 (the initialiser), not E12.
                if is_reserved_name(&name) {
                    self.error(format!("{E26}: `{name}` is a reserved word"), stmt);
                }
                let declared = child_nodes(stmt)
                    .into_iter()
                    .find(|node| node.rule_name == "type")
                    .and_then(parse_type)
                    .unwrap_or(NibType::U4);
                if let Some(expr) = child_nodes(stmt)
                    .into_iter()
                    .find(|node| node.rule_name == "expr")
                {
                    // The declared type is the context for the RHS (N1, N7).
                    self.infer_expr(
                        expr,
                        env,
                        Want::Value(declared.clone(), E02, format!("let `{name}`")),
                    );
                }
                // The name is visible from the END of its own statement
                // (N7), so it is declared after the initialiser is typed.
                self.reject_function_name_local(&name, stmt);
                self.declare_local(&name, LocalKind::Var, stmt);
                env.insert(name, declared);
            }
            "assign_stmt" => {
                let name = first_name(stmt).unwrap_or_else(|| "<unknown>".to_string());
                if is_reserved_name(&name) {
                    self.error(format!("{E26}: `{name}` is a reserved word"), stmt);
                    return;
                }
                // N7: a `for` variable and a `const` cannot be assigned.  A
                // local that hides a `const` is an ordinary local.
                //
                //     for i: u8 in 0..3 { i = 1; }       // E14
                //     const K: u8 = 1;  ...  K = 2;      // E13
                match self.kinds.get(&name) {
                    Some(LocalKind::Loop) => {
                        self.error(
                            format!("{E14}: the `for` variable `{name}` cannot be assigned"),
                            stmt,
                        );
                        return;
                    }
                    None if self.consts.contains_key(&name) => {
                        self.error(
                            format!("{E13}: the `const` `{name}` cannot be assigned"),
                            stmt,
                        );
                        return;
                    }
                    _ => {}
                }
                let expr = child_nodes(stmt)
                    .into_iter()
                    .find(|node| node.rule_name == "expr");
                if let Some(expected) = env.get(&name).cloned() {
                    if let Some(expr) = expr {
                        self.infer_expr(
                            expr,
                            env,
                            Want::Value(expected, E02, format!("assignment to `{name}`")),
                        );
                    }
                } else {
                    self.error(format!("{E09}: unknown variable `{name}`"), stmt);
                }
            }
            "return_stmt" => {
                // The function's declared return type is the context, so
                // `return 6 * 7` in a `-> u8` fn types the `6 * 7` as u8.
                if let Some(expr) = child_nodes(stmt)
                    .into_iter()
                    .find(|node| node.rule_name == "expr")
                {
                    let want = match ret_ty {
                        Some(t) => Want::Value(t.clone(), E05, "return value".to_string()),
                        None => Want::VoidReturn,
                    };
                    self.infer_expr(expr, env, want);
                }
            }
            "for_stmt" => {
                // `for NAME : type in lo .. hi block` -- the loop variable's
                // declared type is the context for both range bounds and is in
                // scope for the body.
                let var = first_name(stmt).unwrap_or_else(|| "<loopvar>".to_string());
                // N15 first (a reserved word is a syntax error); the clash with
                // a function name is decided after the bounds, as in
                // nib-semantics (the variable is declared in the body's scope).
                if is_reserved_name(&var) {
                    self.error(format!("{E26}: `{var}` is a reserved word"), stmt);
                }
                let var_ty = child_nodes(stmt)
                    .into_iter()
                    .find(|node| node.rule_name == "type")
                    .and_then(parse_type)
                    .unwrap_or(NibType::U4);
                // N8: a bool loop variable is E19 and the bounds are then not
                // checked (one violation, one id).
                let bounds: Vec<&GrammarASTNode> = if var_ty == NibType::Bool {
                    self.error(
                        format!("{E19}: a `for` variable cannot be bool (`{var}`)"),
                        stmt,
                    );
                    Vec::new()
                } else {
                    child_nodes(stmt)
                        .into_iter()
                        .filter(|node| node.rule_name == "expr")
                        .collect()
                };
                for bound in bounds {
                    self.infer_expr(
                        bound,
                        env,
                        Want::Value(var_ty.clone(), E02, format!("for bound of `{var}`")),
                    );
                    // N8: a bound must be a constant expression.  Typing
                    // came first, so a bound that is ALSO ill-typed keeps
                    // its type refusal (only the first refusal is kept).
                    self.refuse_nonconst_bound(bound, &var);
                }
                self.reject_function_name_local(&var, stmt);
                let mut body_env = env.clone();
                body_env.insert(var.clone(), var_ty);
                if let Some(body) = child_nodes(stmt)
                    .into_iter()
                    .find(|node| node.rule_name == "block")
                {
                    // N7: the `for` variable is in the TOP scope of its own
                    // body, next to the body's top-level `let`s.
                    self.push_scope();
                    self.declare_local(&var, LocalKind::Loop, stmt);
                    self.check_block(body, &mut body_env, ret_ty);
                    self.pop_scope();
                }
            }
            "if_stmt" | "while_stmt" => {
                // Recurse into branch blocks so their statements are typed too.
                for child in child_nodes(stmt) {
                    if child.rule_name == "block" {
                        // `if` and `else` bodies are new blocks (N7).
                        let mut branch_env = env.clone();
                        self.push_scope();
                        self.check_block(child, &mut branch_env, ret_ty);
                        self.pop_scope();
                    } else if child.rule_name == "expr" {
                        // The condition is a boolean predicate (E04).
                        self.infer_expr(
                            child,
                            env,
                            Want::Value(NibType::Bool, E04, "condition".to_string()),
                        );
                    }
                }
            }
            "expr_stmt" => {
                // A bare expression (in practice a call): a void call is fine.
                if let Some(expr) = child_nodes(stmt)
                    .into_iter()
                    .find(|node| node.rule_name == "expr")
                {
                    self.infer_expr(expr, env, Want::Statement);
                }
            }
            _ => {}
        }
    }

    /// NIB00 N8: a `for` bound must be a constant expression, built from
    /// literals and `const`s.  A bound that mentions a parameter, a `let`, a
    /// `for` variable, a `static` or a call is `nib.E18-for-bound-nonconst`
    /// (invariant 5: loop bounds are compile-time constants so the trip count
    /// is known).
    ///
    /// ```text
    /// let n: u8 = 3;  for i: u8 in 0..n { }     // E18 (a `let`)
    /// for i: u8 in 0..g() { }                   // E18 (a call)
    /// ```
    ///
    /// A name that resolves to nothing is left to the typing pass (E09).
    fn refuse_nonconst_bound(&mut self, bound: &GrammarASTNode, var: &str) {
        if !self.errors.is_empty() {
            return;
        }
        if let Some((what, node)) = self.first_nonconst(bound) {
            self.error(
                format!("{E18}: the bound of `for {var}` is not a constant expression ({what})"),
                node,
            );
        }
    }

    fn first_nonconst<'n>(&self, node: &'n GrammarASTNode) -> Option<(String, &'n GrammarASTNode)> {
        if node.rule_name == "call_expr" {
            return Some(("a call".to_string(), node));
        }
        if node.rule_name == "primary" {
            let name = node.children.iter().find_map(|c| match c {
                ASTNodeOrToken::Token(t) if t.effective_type_name() == "NAME" => {
                    Some(t.value.as_str())
                }
                _ => None,
            });
            if let Some(name) = name {
                if self.kinds.contains_key(name) {
                    return Some((format!("`{name}` is a local"), node));
                }
                if self.statics.contains_key(name) && !self.consts.contains_key(name) {
                    return Some((format!("`{name}` is a static"), node));
                }
                return None;
            }
        }
        child_nodes(node)
            .into_iter()
            .find_map(|child| self.first_nonconst(child))
    }

    // ------------------------------------------------------------------
    // Expression typing -- NIB00 N1 (sibling typing) and N2-N5 (operators)
    // ------------------------------------------------------------------
    //
    // The rule that matters most is N1: an integer literal has no type of its
    // own.  A *literal-only* operand (a maximal literal-only subtree, "MLS")
    // takes the type of its SIBLING operand first, then the type the position
    // expects, then the default `u8`.  The checker therefore does NOT push the
    // expected type down into an operator's operands: in `f() + 1 == 2` the
    // expected type of the whole condition is `bool`, which says nothing about
    // the `1`; its sibling `f()` (u8) does.  An earlier version pushed the
    // expected type down and fell back to "<= 15 means u4" for the literal,
    // which refused valid programs (`U8 vs U4`) and left arithmetic untyped
    // (so it was never masked).
    //
    // `eval` types an expression bottom-up and returns a [`Side`]: either a
    // concrete type, or a literal-only subtree still waiting for its type.
    // `combine` applies one operator to two sides; `finish` applies what the
    // surrounding position expects.

    fn infer_expr(
        &mut self,
        node: &GrammarASTNode,
        env: &HashMap<String, NibType>,
        want: Want,
    ) -> Option<NibType> {
        let side = self.eval(node, env);
        self.finish(node, side, want)
    }

    /// Apply what a position wants to an evaluated expression (N1 steps 1-3).
    fn finish(&mut self, node: &GrammarASTNode, side: Side, want: Want) -> Option<NibType> {
        match side {
            Side::Failed => None,
            Side::Lit(lit) => {
                let (ty, what) = match want {
                    Want::Value(NibType::Bool, id, what) => {
                        self.error(format!("{id}: {what} expects Bool, got a number"), node);
                        return None;
                    }
                    Want::Value(t, _, what) => {
                        let phrase = format!("{what} expects {t:?}");
                        (t, phrase)
                    }
                    // Default rule: a literal-only expression with nothing
                    // else to go on is a u8.
                    // N10: a value returned from a void function is E05 and
                    // none of its tokens is range-checked (`return 300;`).
                    Want::VoidReturn => {
                        self.error(format!("{E05}: a void function returns no value"), node);
                        return None;
                    }
                    Want::Any | Want::Statement => (NibType::U8, "operand".to_string()),
                };
                self.type_lit(&lit, &ty, &what);
                Some(ty)
            }
            Side::Typed(NibType::Void) => match want {
                Want::Statement => None,
                _ => {
                    self.error(format!("{E23}: a void call has no value"), node);
                    None
                }
            },
            Side::Typed(t) => {
                if matches!(want, Want::VoidReturn) {
                    self.error(format!("{E05}: a void function returns no value"), node);
                    return None;
                }
                if let Want::Value(w, id, what) = want {
                    if t != w {
                        self.error(format!("{id}: {what} expects {w:?}, got {t:?}"), node);
                        return None;
                    }
                }
                Some(t)
            }
        }
    }

    fn record(&mut self, node: &GrammarASTNode, side: &Side) {
        if let Side::Typed(t) = side {
            if *t != NibType::Void {
                self.types.insert(node_key(node), t.clone());
            }
        }
    }

    /// Evaluate an operand: like `eval`, but a void call is E23 here.
    fn eval_operand<'a>(
        &mut self,
        node: &'a GrammarASTNode,
        env: &HashMap<String, NibType>,
    ) -> Side<'a> {
        match self.eval(node, env) {
            Side::Typed(NibType::Void) => {
                self.error(format!("{E23}: a void call has no value"), node);
                Side::Failed
            }
            other => other,
        }
    }

    fn eval<'a>(&mut self, node: &'a GrammarASTNode, env: &HashMap<String, NibType>) -> Side<'a> {
        if is_lit(node) {
            return Side::Lit(Lit {
                nodes: vec![node],
                ops: Vec::new(),
            });
        }
        let side = match node.rule_name.as_str() {
            "or_expr" | "and_expr" | "eq_expr" | "cmp_expr" | "add_expr" | "shift_expr"
            | "mul_expr" | "bitwise_expr" => self.eval_chain(node, env),
            "unary_expr" => self.eval_unary(node, env),
            "primary" => self.eval_primary(node, env),
            "call_expr" => self.eval_call(node, env),
            // `expr` and any other single-child wrapper.
            _ => match child_nodes(node).as_slice() {
                [only] => self.eval(only, env),
                _ => {
                    self.error(
                        format!("unsupported expression node `{}`", node.rule_name),
                        node,
                    );
                    Side::Failed
                }
            },
        };
        self.record(node, &side);
        side
    }

    /// A left-associative operator chain `x0 op1 x1 op2 x2 ...`.  Each step is
    /// one binary operator whose left side is everything before it, exactly
    /// the binary tree the reference checker builds, so chains of ANY length
    /// are typed operator by operator (never "the first two operands only").
    fn eval_chain<'a>(
        &mut self,
        node: &'a GrammarASTNode,
        env: &HashMap<String, NibType>,
    ) -> Side<'a> {
        let operands = child_nodes(node);
        let ops: Vec<Option<Op>> = node
            .children
            .iter()
            .filter_map(|c| match c {
                ASTNodeOrToken::Token(t) => Some(op_of(&t.value, t.effective_type_name())),
                ASTNodeOrToken::Node(_) => None,
            })
            .collect();
        if operands.len() == 1 && ops.is_empty() {
            return self.eval(operands[0], env);
        }
        if ops.len() + 1 != operands.len() {
            self.error("malformed operator chain", node);
            return Side::Failed;
        }
        let mut acc = self.eval_operand(operands[0], env);
        for (i, op) in ops.iter().enumerate() {
            let rhs = self.eval_operand(operands[i + 1], env);
            acc = match op {
                Some(op) => self.combine(node, *op, acc, rhs),
                None => {
                    self.error("unknown operator", node);
                    Side::Failed
                }
            };
        }
        acc
    }

    /// One binary operator over two sides (NIB00 N1 sibling rule, id
    /// precedence: operator domain E03 before operand pair E02).
    fn combine<'a>(
        &mut self,
        node: &'a GrammarASTNode,
        op: Op,
        left: Side<'a>,
        right: Side<'a>,
    ) -> Side<'a> {
        if matches!(op, Op::LogAnd | Op::LogOr) {
            let both_bool = matches!(left, Side::Typed(NibType::Bool))
                && matches!(right, Side::Typed(NibType::Bool));
            if matches!(left, Side::Failed) || matches!(right, Side::Failed) {
                return Side::Failed;
            }
            if !both_bool {
                self.error(
                    format!("{E03}: {BINARY}: `&&` and `||` take two bool operands"),
                    node,
                );
                return Side::Failed;
            }
            return Side::Typed(NibType::Bool);
        }
        let operand_ty = match (left, right) {
            (Side::Failed, _) | (_, Side::Failed) => return Side::Failed,
            (Side::Typed(a), Side::Typed(b)) => {
                for t in [&a, &b] {
                    if !in_domain(op, t) {
                        self.error(
                            format!("{E03}: {BINARY}: operator not defined on {t:?}"),
                            node,
                        );
                        return Side::Failed;
                    }
                }
                if a != b {
                    self.error(format!("{E02}: {BINARY}: {a:?} vs {b:?}"), node);
                    return Side::Failed;
                }
                a
            }
            // One literal-only operand takes its sibling's type (N1 rule 1).
            (Side::Typed(t), Side::Lit(l)) | (Side::Lit(l), Side::Typed(t)) => {
                if !in_domain(op, &t) {
                    self.error(
                        format!("{E03}: {BINARY}: operator not defined on {t:?}"),
                        node,
                    );
                    return Side::Failed;
                }
                if t == NibType::Bool {
                    self.error(
                        format!("{E02}: {BINARY}: a number compared with a bool"),
                        node,
                    );
                    return Side::Failed;
                }
                self.type_lit(&l, &t, BINARY);
                t
            }
            // Two literal-only operands.  Arithmetic of two of them is itself
            // literal-only (still waiting for a type); only a comparison gets
            // a result, and then neither side types the other: both default
            // to u8 (N1 rule 3).
            (Side::Lit(mut l), Side::Lit(r)) => {
                if !is_comparison(op) {
                    l.nodes.extend(r.nodes);
                    l.ops.extend(r.ops);
                    l.ops.push((op, node));
                    return Side::Lit(l);
                }
                self.type_lit(&l, &NibType::U8, BINARY);
                self.type_lit(&r, &NibType::U8, BINARY);
                NibType::U8
            }
        };
        Side::Typed(if is_comparison(op) {
            NibType::Bool
        } else {
            operand_ty
        })
    }

    fn eval_unary<'a>(
        &mut self,
        node: &'a GrammarASTNode,
        env: &HashMap<String, NibType>,
    ) -> Side<'a> {
        let Some(inner) = child_nodes(node)
            .into_iter()
            .find(|child| is_expr_rule(&child.rule_name))
        else {
            self.error("empty unary expression", node);
            return Side::Failed;
        };
        match unary_op(node) {
            Some('!') => {
                // `!` takes a bool; a number operand is E03 (N5).
                self.infer_expr(
                    inner,
                    env,
                    Want::Value(NibType::Bool, E03, format!("{BINARY}: `!` operand")),
                );
                Side::Typed(NibType::Bool)
            }
            Some('~') => match self.eval_operand(inner, env) {
                Side::Typed(t) if matches!(t, NibType::U4 | NibType::U8) => Side::Typed(t),
                Side::Typed(_) => {
                    self.error(
                        format!("{E03}: {BINARY}: `~` needs a u4 or u8 operand"),
                        node,
                    );
                    Side::Failed
                }
                other => other,
            },
            _ => self.eval(inner, env),
        }
    }

    fn eval_primary<'a>(
        &mut self,
        node: &'a GrammarASTNode,
        env: &HashMap<String, NibType>,
    ) -> Side<'a> {
        for child in &node.children {
            if let ASTNodeOrToken::Token(t) = child {
                if t.value == "true" || t.value == "false" {
                    return Side::Typed(NibType::Bool);
                }
            }
        }
        // A call is a `call_expr` child.  Type it from the callee's signature,
        // never by scanning for a NAME token (which would pick up an
        // *argument's* type).
        let children = child_nodes(node);
        if let Some(call) = children.iter().find(|c| c.rule_name == "call_expr") {
            return self.eval(call, env);
        }
        // Parentheses contain an `expr` child.
        if let Some(inner) = children.iter().find(|c| c.rule_name == "expr") {
            return self.eval(inner, env);
        }
        if let Some(name) = node.children.iter().find_map(|c| match c {
            ASTNodeOrToken::Token(t) if t.effective_type_name() == "NAME" => Some(t.value.clone()),
            _ => None,
        }) {
            if is_reserved_name(&name) {
                self.error(format!("{E26}: `{name}` is a reserved word"), node);
                return Side::Failed;
            }
            return match env.get(&name) {
                Some(t) => Side::Typed(t.clone()),
                None => {
                    self.error(format!("{E09}: unknown variable `{name}`"), node);
                    Side::Failed
                }
            };
        }
        if let [only] = children.as_slice() {
            return self.eval(only, env);
        }
        self.error("unsupported primary expression", node);
        Side::Failed
    }

    /// A call `NAME ( args )`: the result is the callee's declared return type
    /// (a void callee gives `Typed(Void)`), the argument count must match
    /// (E07) and every argument is checked against its parameter type (E08,
    /// with the parameter type as the literal's expected width, so
    /// `f(200 + 100)` to a `u8` parameter wraps like any other u8 arithmetic).
    fn eval_call<'a>(
        &mut self,
        node: &'a GrammarASTNode,
        env: &HashMap<String, NibType>,
    ) -> Side<'a> {
        let name = first_name(node).unwrap_or_default();
        if is_reserved_name(&name) {
            self.error(format!("{E26}: `{name}` is a reserved word"), node);
            return Side::Failed;
        }
        let args: Vec<&GrammarASTNode> = child_nodes(node)
            .into_iter()
            .find(|child| child.rule_name == "arg_list")
            .map(|list| {
                child_nodes(list)
                    .into_iter()
                    .filter(|child| is_expr_rule(&child.rule_name))
                    .collect()
            })
            .unwrap_or_default();

        // NIB00 N10/N13: `print` is not a Nib construct, so `print(x)` is an
        // ordinary unknown function (E10) like any other undeclared name.
        //
        // N17 (14a): `lo hi widen digit` are looked up first.  No user
        // function can share their names (E11), so the order is not
        // observable; they follow the ordinary call rules (arity E07,
        // argument type E08, literal range E01) with their fixed signatures.
        // N18: the three port built-ins are looked up the same way, but their
        // first argument is not a value: it is a literal port selector.
        if let Some(port) = PortBuiltin::from_name(&name) {
            return self.eval_port_call(port, &args, node, env);
        }
        let signature = builtin_signature(&name).or_else(|| self.fns.get(&name).cloned());
        let Some((params, ret)) = signature else {
            self.error(format!("{E10}: unknown function `{name}`"), node);
            for arg in args {
                self.infer_expr(arg, env, Want::Any);
            }
            return Side::Failed;
        };
        if name == "main" {
            self.error(format!("{E22}: a call to main is not allowed"), node);
            return Side::Failed;
        }
        if args.len() != params.len() {
            self.error(
                format!(
                    "{E07}: `{name}` takes {} arguments, got {}",
                    params.len(),
                    args.len()
                ),
                node,
            );
            for arg in args {
                self.infer_expr(arg, env, Want::Any);
            }
            return Side::Failed;
        }
        for (arg, param) in args.into_iter().zip(params) {
            self.infer_expr(arg, env, Want::Value(param, E08, "argument".to_string()));
        }
        Side::Typed(ret.unwrap_or(NibType::Void))
    }

    /// NIB00 N18: check one port operation.
    ///
    /// ```text
    /// port_read(P)          P: literal 0..15                -> u4
    /// port_write(P, v)      P: literal 0..15, v: u4         -> void
    /// ram_port_write(P, v)  P: literal 0..3,  v: u4         -> void
    /// ```
    ///
    /// The order of the refusals is the spec's: arity (E07), then the selector
    /// (E29), then the value's type (E08, or E01 for a literal too large).
    /// The selector is never typed as an expression: it names a port, it is
    /// not a run-time value, so `port_write(P, 1)` with a `const P` is E29 and
    /// not a second, confusing type error.
    fn eval_port_call<'a>(
        &mut self,
        port: PortBuiltin,
        args: &[&'a GrammarASTNode],
        node: &'a GrammarASTNode,
        env: &HashMap<String, NibType>,
    ) -> Side<'a> {
        let name = port.name();
        if args.len() != port.arity() {
            self.error(
                format!(
                    "{E07}: `{name}` takes {} arguments, got {}",
                    port.arity(),
                    args.len()
                ),
                node,
            );
            for arg in args {
                self.infer_expr(arg, env, Want::Any);
            }
            return Side::Failed;
        }
        if port_selector(args[0]).is_none_or(|n| n > u64::from(port.max_selector())) {
            self.error(
                format!(
                    "{E29}: the port of `{name}` must be an integer literal from 0 to {}",
                    port.max_selector()
                ),
                args[0],
            );
        }
        if let Some(value) = args.get(1) {
            self.infer_expr(
                value,
                env,
                Want::Value(NibType::U4, E08, "argument".to_string()),
            );
        }
        Side::Typed(match port {
            PortBuiltin::Read => NibType::U4,
            PortBuiltin::Write | PortBuiltin::RamWrite => NibType::Void,
        })
    }

    /// N1 steps 2-3 for a literal-only subtree: give type `t` to every node
    /// of it, check each operator is defined on `t` (E03) and each literal
    /// token fits `t` (E01).
    fn type_lit(&mut self, lit: &Lit, t: &NibType, what: &str) {
        for (op, node) in &lit.ops {
            if !in_domain(*op, t) {
                self.error(
                    format!("{E03}: {BINARY}: operator not defined on {t:?}"),
                    node,
                );
            }
        }
        for node in &lit.nodes {
            self.type_lit_tree(node, t, what);
        }
    }

    fn type_lit_tree(&mut self, node: &GrammarASTNode, t: &NibType, what: &str) {
        self.types.insert(node_key(node), t.clone());
        if is_chain_rule(&node.rule_name) {
            for child in &node.children {
                if let ASTNodeOrToken::Token(tok) = child {
                    if let Some(op) = op_of(&tok.value, tok.effective_type_name()) {
                        if !in_domain(op, t) {
                            self.error(
                                format!("{E03}: {BINARY}: operator not defined on {t:?}"),
                                node,
                            );
                        }
                    }
                }
            }
        }
        for child in &node.children {
            match child {
                ASTNodeOrToken::Node(inner) => self.type_lit_tree(inner, t, what),
                ASTNodeOrToken::Token(tok) => {
                    let kind = tok.effective_type_name();
                    if kind == "INT_LIT" || kind == "HEX_LIT" {
                        let value = literal_value(&tok.value);
                        if value > max_of(t) {
                            self.error(
                                format!("{E01}: {what}: literal {} does not fit {t:?}", tok.value),
                                node,
                            );
                        }
                    } else if tok.value == "~" && *t == NibType::Bcd {
                        self.error(format!("{E03}: {BINARY}: `~` is not defined on bcd"), node);
                    }
                }
            }
        }
    }

    /// Record a refusal.  Like the reference checker, only the FIRST refusal of
    /// a program is kept: everything after it is a consequence of checking on
    /// past an invalid program (a `let` that was refused still declares its
    /// variable, so a later use would raise a second, misleading error).
    /// NIB00 N15: `break continue u4 u8 bcd bool` are reserved in v1, and
    /// "using any of them as a variable or function name is `nib.E26-syntax`".
    /// The lexer hands them over as ordinary NAME tokens, so the checker is
    /// where the rule lives.  Use sites, `let`s, parameters and loop
    /// variables are checked where they are walked; this covers the three
    /// top-level declarations (`fn`, `const`, `static`), which are refused
    /// even when nothing in the program refers to them.
    fn refuse_reserved_declaration(&mut self, name: &str, decl: &GrammarASTNode) {
        if is_reserved_name(name) {
            self.error(format!("{E26}: `{name}` is a reserved word"), decl);
        }
    }

    fn error(&mut self, message: impl Into<String>, node: &GrammarASTNode) {
        if !self.errors.is_empty() {
            return;
        }
        self.errors.push(TypeErrorDiagnostic {
            message: message.into(),
            line: node.start_line.unwrap_or(1),
            column: node.start_column.unwrap_or(1),
        });
    }
}

/// NIB00 N17 (14a): the four conversion built-ins.  They are total and pure,
/// and are called like functions:
///
/// | built-in    | signature       | value                     |
/// |-------------|-----------------|---------------------------|
/// | `lo(x)`     | `u8 -> u4`      | `x mod 16`                |
/// | `hi(x)`     | `u8 -> u4`      | `floor(x / 16)`           |
/// | `widen(x)`  | `u4 -> u8`      | the same integer          |
/// | `digit(x)`  | `bcd -> u4`     | the same integer (0 to 9) |
///
/// There is deliberately no `u4 -> bcd` (partial) and no `bool` conversion.
fn builtin_signature(name: &str) -> Option<(Vec<NibType>, Option<NibType>)> {
    match name {
        "lo" | "hi" => Some((vec![NibType::U8], Some(NibType::U4))),
        "widen" => Some((vec![NibType::U4], Some(NibType::U8))),
        "digit" => Some((vec![NibType::Bcd], Some(NibType::U4))),
        _ => None,
    }
}

/// True for the built-in names of N17 and N18 (case-sensitive: `Lo` is an
/// ordinary name).  None of them can be declared by a program.
fn is_builtin_name(name: &str) -> bool {
    builtin_signature(name).is_some() || PortBuiltin::from_name(name).is_some()
}

/// The three NIB00 N18 port built-ins.
///
/// They reach the MCS-4 ports: `port_read` / `port_write` use the I/O lines of
/// a ROM chip (`RDR` / `WRR`), `ram_port_write` the output lines of a RAM chip
/// (`WMP`).  Shared with `nib-iir-compiler` so the checker and the code
/// generator cannot disagree about a name, an arity or a port range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortBuiltin {
    /// `port_read(P) -> u4`.
    Read,
    /// `port_write(P, v)`.
    Write,
    /// `ram_port_write(P, v)`.
    RamWrite,
}

impl PortBuiltin {
    /// The port built-in called `name`, if there is one.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "port_read" => Some(Self::Read),
            "port_write" => Some(Self::Write),
            "ram_port_write" => Some(Self::RamWrite),
            _ => None,
        }
    }

    /// The source-level name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "port_read",
            Self::Write => "port_write",
            Self::RamWrite => "ram_port_write",
        }
    }

    /// How many arguments the call takes, the selector included.
    pub fn arity(self) -> usize {
        match self {
            Self::Read => 1,
            Self::Write | Self::RamWrite => 2,
        }
    }

    /// The largest port selector: 16 ROM chips, or the 4 RAM chips of bank 0.
    pub fn max_selector(self) -> u8 {
        match self {
            Self::Read | Self::Write => 15,
            Self::RamWrite => 3,
        }
    }
}

/// The value of a port selector: an integer literal, possibly parenthesised
/// (NIB00 N18).  `None` for anything else: a name, an operator, a call.
///
/// The walk descends through the grammar's one-child precedence wrappers.  A
/// wrapper with any token is an operator (`~3`, `1 + 1`); a `primary` may hold
/// only its two parentheses.
///
/// ```text
/// 3, 0x0F, ((2))   -> Some
/// P, 1 + 1, ~0     -> None
/// ```
pub fn port_selector(node: &GrammarASTNode) -> Option<u64> {
    let mut node = node;
    loop {
        if node.rule_name == "primary" {
            for child in &node.children {
                if let ASTNodeOrToken::Token(t) = child {
                    if matches!(t.effective_type_name(), "INT_LIT" | "HEX_LIT") {
                        return Some(literal_value(&t.value));
                    }
                }
            }
        }
        let parens_only = node.children.iter().all(|child| match child {
            ASTNodeOrToken::Token(t) => {
                node.rule_name == "primary" && matches!(t.value.as_str(), "(" | ")")
            }
            ASTNodeOrToken::Node(_) => true,
        });
        match child_nodes(node).as_slice() {
            [only] if parens_only => node = only,
            _ => return None,
        }
    }
}

/// The precedence level of N6 for the three levels that may not be mixed
/// without parentheses (N17, 14b), named by the grammar rule that holds the
/// chain: 5 additive (`+ - +% +?`), 6 shift (`<< >>`), 7 bitwise (`& | ^`).
/// `nib.grammar` gives each level its own rule, and every operator token of a
/// chain belongs to that rule's level, so the rule name is the level.
fn mixable_level(rule: &str) -> Option<u8> {
    match rule {
        "add_expr" => Some(5),
        "shift_expr" => Some(6),
        "bitwise_expr" => Some(7),
        _ => None,
    }
}

/// The level of the *unparenthesised binary operator* an operand node stands
/// for, or `None` when the operand is not one (a literal, a name, a call, a
/// unary operation, a parenthesised expression, or a binary operator of some
/// other level such as `<` or `&&`).
///
/// The grammar tree wraps every operand in one node per precedence level, so
/// `b` in `a + b` arrives as the nest `shift_expr`, `mul_expr`, `bitwise_expr`,
/// `unary_expr`, `primary`.  A chain node with no operator token is such a wrapper: look
/// through it.  The walk stops at `primary`, which is where a parenthesised
/// expression lives (`LPAREN expr RPAREN`): that is exactly how parentheses
/// exempt an operand, with no change to the parser or the grammar.
fn operand_level(mut node: &GrammarASTNode) -> Option<u8> {
    loop {
        let has_operator = node
            .children
            .iter()
            .any(|c| matches!(c, ASTNodeOrToken::Token(_)));
        if has_operator {
            return mixable_level(&node.rule_name);
        }
        match child_nodes(node).as_slice() {
            [only] if is_chain_rule(&node.rule_name) || node.rule_name == "expr" => {
                node = only;
            }
            _ => return None,
        }
    }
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

fn is_expr_rule(name: &str) -> bool {
    matches!(
        name,
        "expr"
            | "or_expr"
            | "and_expr"
            | "eq_expr"
            | "cmp_expr"
            | "add_expr"
            | "shift_expr"
            | "mul_expr"
            | "bitwise_expr"
            | "unary_expr"
            | "primary"
            | "call_expr"
    )
}

fn first_name(node: &GrammarASTNode) -> Option<String> {
    node.children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(token) if token.effective_type_name() == "NAME" => {
            Some(token.value.clone())
        }
        ASTNodeOrToken::Token(_) => None,
        ASTNodeOrToken::Node(inner) => first_name(inner),
    })
}

/// NIB00 N10 "missing return", the syntactic rule: a statement list
/// *definitely returns* if one of its statements is a `return`, or is an `if`
/// with an `else` where both blocks definitely return.  A `for` loop never
/// counts (its body might run zero times).  Statements after a definite
/// return are dead code and do not matter.
fn block_definitely_returns(block: &GrammarASTNode) -> bool {
    child_nodes(block).into_iter().any(|stmt| {
        let stmt = if stmt.rule_name == "stmt" {
            match child_nodes(stmt).first() {
                Some(inner) => *inner,
                None => return false,
            }
        } else {
            stmt
        };
        match stmt.rule_name.as_str() {
            "return_stmt" => true,
            "if_stmt" => {
                let blocks: Vec<&GrammarASTNode> = child_nodes(stmt)
                    .into_iter()
                    .filter(|c| c.rule_name == "block")
                    .collect();
                blocks.len() == 2 && blocks.iter().all(|b| block_definitely_returns(b))
            }
            _ => false,
        }
    })
}

fn fn_decl_node(decl: &GrammarASTNode) -> Option<&GrammarASTNode> {
    if decl.rule_name == "fn_decl" {
        Some(decl)
    } else if decl.rule_name == "top_decl" {
        child_nodes(decl)
            .into_iter()
            .find(|node| node.rule_name == "fn_decl")
    } else {
        None
    }
}

fn const_decl_node(decl: &GrammarASTNode) -> Option<&GrammarASTNode> {
    if decl.rule_name == "const_decl" {
        Some(decl)
    } else if decl.rule_name == "top_decl" {
        child_nodes(decl)
            .into_iter()
            .find(|node| node.rule_name == "const_decl")
    } else {
        None
    }
}

fn static_decl_node(decl: &GrammarASTNode) -> Option<&GrammarASTNode> {
    if decl.rule_name == "static_decl" {
        Some(decl)
    } else if decl.rule_name == "top_decl" {
        child_nodes(decl)
            .into_iter()
            .find(|node| node.rule_name == "static_decl")
    } else {
        None
    }
}

fn first_token_value(node: &GrammarASTNode) -> Option<String> {
    node.children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(token) => Some(token.value.clone()),
        ASTNodeOrToken::Node(inner) => first_token_value(inner),
    })
}

/// Extract `(param_name, NibType)` pairs from a `fn_decl`'s `param_list`
/// (`param = NAME COLON type`). Used to seed the function env so a parameter's
/// uses (and any `return param`/arithmetic over it) type at its declared width.
fn extract_params(fn_decl: &GrammarASTNode) -> Vec<(String, NibType)> {
    let mut out = Vec::new();
    for child in child_nodes(fn_decl) {
        if child.rule_name == "param_list" {
            for param in child_nodes(child) {
                if param.rule_name == "param" {
                    if let (Some(name), Some(ty)) = (
                        first_name(param),
                        child_nodes(param)
                            .into_iter()
                            .find(|n| n.rule_name == "type")
                            .and_then(parse_type),
                    ) {
                        out.push((name, ty));
                    }
                }
            }
        }
    }
    out
}

fn parse_type(node: &GrammarASTNode) -> Option<NibType> {
    match first_token_value(node)?.as_str() {
        "u4" => Some(NibType::U4),
        "u8" => Some(NibType::U8),
        "bcd" => Some(NibType::Bcd),
        "bool" => Some(NibType::Bool),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Refusal ids (NIB00 section "the refusal catalogue").  Messages begin with the
// catalogue id so callers and tests can match on it.
// ---------------------------------------------------------------------------
const E01: &str = "nib.E01-literal-range";
const E02: &str = "nib.E02-type-mismatch";
const E03: &str = "nib.E03-operator-type";
const E04: &str = "nib.E04-condition-not-bool";
const E05: &str = "nib.E05-return-type";
const E07: &str = "nib.E07-arity";
const E08: &str = "nib.E08-arg-type";
const E09: &str = "nib.E09-unknown-name";
const E10: &str = "nib.E10-unknown-function";
const E06: &str = "nib.E06-missing-return";
const E11: &str = "nib.E11-duplicate-global";
const E12: &str = "nib.E12-duplicate-local";
const E13: &str = "nib.E13-assign-const";
const E14: &str = "nib.E14-assign-loop-var";
const E17: &str = "nib.E17-static-ram";
const E18: &str = "nib.E18-for-bound-nonconst";
const E20: &str = "nib.E20-no-main";
const E21: &str = "nib.E21-main-signature";
const E25: &str = "nib.E25-not-in-v1";

/// NIB00 N12: the language limit on statics, 256 nibbles = 128 bytes.
const STATIC_RAM_NIBBLES: usize = 256;
const E22: &str = "nib.E22-call-main";
const E19: &str = "nib.E19-for-var-type";
const E23: &str = "nib.E23-void-value";
const E24: &str = "nib.E24-nonconst-init";
const E26: &str = "nib.E26-syntax";
const E27: &str = "nib.E27-limit";
const E28: &str = "nib.E28-mixed-precedence";
const E29: &str = "nib.E29-port-selector";

/// Names the lexer does not reserve but NIB00 N15 does ("also reserved in
/// v1"): the type names and the two loop words Nib refuses.  Using one as a
/// name is `nib.E26-syntax`, never an unknown-name error.
fn is_reserved_name(name: &str) -> bool {
    matches!(name, "break" | "continue" | "u4" | "u8" | "bcd" | "bool")
}

/// Wording shared by the operand-level refusals (E02 operand pair, E03
/// operator domain, E01 literal beside a sibling), kept from the checker's
/// earlier "binary expression type mismatch" diagnostics so tools that
/// classify a refusal by its text keep recognising it.
const BINARY: &str = "binary expression type mismatch";

/// What a position expects of an expression.
#[derive(Debug, Clone)]
enum Want {
    /// Exactly this type; a mismatch is refused with this id.  The third field
    /// names the position in the message ("let `a`", "return value", ...).
    Value(NibType, &'static str, String),
    /// Any value; a literal-only expression defaults to `u8`.
    Any,
    /// An expression statement: like `Any`, but a void call is allowed.
    Statement,
    /// The value of `return e;` in a void function: any value is
    /// `nib.E05-return-type` (N10), a void call is E23 as everywhere.
    VoidReturn,
}

/// A literal-only subtree (an "MLS") waiting for a type: the operand nodes it
/// is made of, plus the operators already folded into it (a prefix of a chain
/// such as the `1 + 2` of `1 + 2 + x`).
struct Lit<'a> {
    nodes: Vec<&'a GrammarASTNode>,
    ops: Vec<(Op, &'a GrammarASTNode)>,
}

/// One side of a binary operator after evaluation.
enum Side<'a> {
    Typed(NibType),
    Lit(Lit<'a>),
    /// An error was already reported; stay quiet downstream.
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Add,
    Sub,
    WrapAdd,
    SatAdd,
    Mul,
    Div,
    Mod,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    LogAnd,
    LogOr,
}

fn op_of(value: &str, kind: &str) -> Option<Op> {
    Some(match (value, kind) {
        ("+", _) | (_, "PLUS") => Op::Add,
        ("-", _) | (_, "MINUS") => Op::Sub,
        ("+%", _) | (_, "WRAP_ADD") => Op::WrapAdd,
        ("+?", _) | (_, "SAT_ADD") => Op::SatAdd,
        ("*", _) | (_, "STAR") => Op::Mul,
        ("/", _) | (_, "SLASH") => Op::Div,
        ("%", _) | (_, "PERCENT") => Op::Mod,
        ("&", _) | (_, "AMP") => Op::And,
        ("|", _) | (_, "PIPE") => Op::Or,
        ("^", _) | (_, "CARET") => Op::Xor,
        ("<<", _) | (_, "SHL") => Op::Shl,
        (">>", _) | (_, "SHR") => Op::Shr,
        ("==", _) | (_, "EQ_EQ") => Op::Eq,
        ("!=", _) | (_, "NEQ") => Op::Ne,
        ("<", _) | (_, "LT") => Op::Lt,
        (">", _) | (_, "GT") => Op::Gt,
        ("<=", _) | (_, "LEQ") => Op::Le,
        (">=", _) | (_, "GEQ") => Op::Ge,
        ("&&", _) | (_, "LAND") => Op::LogAnd,
        ("||", _) | (_, "LOR") => Op::LogOr,
        _ => return None,
    })
}

/// The operator domain of N2-N5: may `op` be applied to operands of type `t`?
fn in_domain(op: Op, t: &NibType) -> bool {
    match op {
        Op::Add | Op::SatAdd => *t != NibType::Bool,
        Op::Sub
        | Op::WrapAdd
        | Op::Mul
        | Op::Div
        | Op::Mod
        | Op::And
        | Op::Or
        | Op::Xor
        | Op::Shl
        | Op::Shr => matches!(t, NibType::U4 | NibType::U8),
        Op::Eq | Op::Ne => true,
        Op::Lt | Op::Gt | Op::Le | Op::Ge | Op::LogAnd | Op::LogOr => *t != NibType::Bool,
    }
}

fn is_comparison(op: Op) -> bool {
    matches!(op, Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge)
}

fn is_chain_rule(name: &str) -> bool {
    matches!(
        name,
        "or_expr"
            | "and_expr"
            | "eq_expr"
            | "cmp_expr"
            | "add_expr"
            | "shift_expr"
            | "mul_expr"
            | "bitwise_expr"
    )
}

fn node_key(node: &GrammarASTNode) -> usize {
    node as *const GrammarASTNode as usize
}

/// The leading `!` / `~` of a `unary_expr`, if any.
fn unary_op(node: &GrammarASTNode) -> Option<char> {
    node.children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(t) if t.value == "!" || t.effective_type_name() == "BANG" => {
            Some('!')
        }
        ASTNodeOrToken::Token(t) if t.value == "~" || t.effective_type_name() == "TILDE" => {
            Some('~')
        }
        _ => None,
    })
}

/// Is `node` literal-only: built from integer literals, `~` and the
/// arithmetic / bitwise / shift operators alone (N1)?  A comparison, `&&`,
/// `||`, `!`, a name or a call makes an expression non-literal.
fn is_lit(node: &GrammarASTNode) -> bool {
    match node.rule_name.as_str() {
        "primary" => {
            let literal_token = node.children.iter().any(|c| match c {
                ASTNodeOrToken::Token(t) => {
                    matches!(t.effective_type_name(), "INT_LIT" | "HEX_LIT")
                }
                ASTNodeOrToken::Node(_) => false,
            });
            if literal_token {
                return true;
            }
            let children = child_nodes(node);
            match children.as_slice() {
                [only] if only.rule_name == "expr" => is_lit(only),
                _ => false,
            }
        }
        "unary_expr" => match unary_op(node) {
            Some('!') => false,
            _ => child_nodes(node)
                .into_iter()
                .find(|c| is_expr_rule(&c.rule_name))
                .is_some_and(is_lit),
        },
        "call_expr" => false,
        name if is_chain_rule(name) => {
            let operands = child_nodes(node);
            let ops_literal = node.children.iter().all(|c| match c {
                ASTNodeOrToken::Token(t) => op_of(&t.value, t.effective_type_name())
                    .is_some_and(|op| !is_comparison(op) && !matches!(op, Op::LogAnd | Op::LogOr)),
                ASTNodeOrToken::Node(_) => true,
            });
            ops_literal && operands.iter().all(|c| is_lit(c))
        }
        _ => {
            let children = child_nodes(node);
            matches!(children.as_slice(), [only] if is_lit(only))
        }
    }
}

/// The value of an integer literal token, saturating (a literal too large for
/// every type is E01 whatever its exact size).
fn literal_value(text: &str) -> u64 {
    let digits: String = text.chars().filter(|c| *c != '_').collect();
    let parsed = match digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
    {
        Some(hex) => u64::from_str_radix(hex, 16),
        None => digits.parse::<u64>(),
    };
    parsed.unwrap_or(u64::MAX)
}

fn max_of(t: &NibType) -> u64 {
    match t {
        NibType::U4 => 15,
        NibType::U8 => 255,
        NibType::Bcd => 9,
        NibType::Bool | NibType::Void => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_source_accepts_simple_program() {
        let result = check_source("fn main() { let x: u4 = 5; }");
        assert!(result.ok, "expected success, got {:?}", result.errors);
    }

    #[test]
    fn check_source_rejects_bad_assignment() {
        let result = check_source("fn main() { let x: bool = 1 +% 2; }");
        assert!(!result.ok);
    }

    #[test]
    fn check_source_accepts_static_assignment_across_functions() {
        let result = check_source(
            "static counter: u8 = 40; \
             fn bump(step: u8) -> u8 { counter = counter + step; return counter; } \
             fn main() -> u8 { let a: u8 = bump(1); let b: u8 = bump(1); return counter; }",
        );
        assert!(result.ok, "expected success, got {:?}", result.errors);
    }

    #[test]
    fn check_source_rejects_static_initializer_wrong_width() {
        let result = check_source("static small: u4 = 16; fn main() {}");
        assert!(!result.ok);
        assert!(
            result
                .errors
                .iter()
                .any(|err| err.message.contains("nib.E01-literal-range")),
            "expected static width error, got {:?}",
            result.errors
        );
    }

    #[test]
    fn check_source_accepts_const_expression_initializer() {
        let result = check_source("const N: u8 = 6 + 36; fn main() -> u8 { return N; }");
        assert!(result.ok, "expected success, got {:?}", result.errors);
    }

    #[test]
    fn check_source_rejects_const_initializer_wrong_width() {
        let result = check_source("const small: u4 = 16; fn main() {}");
        assert!(!result.ok);
        assert!(
            result
                .errors
                .iter()
                .any(|err| err.message.contains("nib.E01-literal-range")),
            "expected const width error, got {:?}",
            result.errors
        );
    }

    #[test]
    fn check_source_accepts_static_expression_using_const() {
        let result =
            check_source("const BASE: u8 = 40 + 1; static counter: u8 = BASE + 1; fn main() {}");
        assert!(result.ok, "expected success, got {:?}", result.errors);
    }

    #[test]
    fn check_source_accepts_logical_not_condition() {
        let result = check_source("fn main() -> u8 { if !(1 == 2) { return 42; } return 0; }");
        assert!(result.ok, "expected success, got {:?}", result.errors);
    }

    #[test]
    fn check_source_accepts_logical_not_bool_binding() {
        let result = check_source("fn main() { let b: bool = !false; }");
        assert!(result.ok, "expected success, got {:?}", result.errors);
    }

    #[test]
    fn check_source_accepts_numeric_shifts() {
        let result = check_source("fn main() -> u8 { return 1 << 5; }");
        assert!(result.ok, "expected success, got {:?}", result.errors);
    }

    #[test]
    fn check_source_accepts_parenthesized_shift_chains() {
        let result = check_source("fn main() -> u8 { return (1 << 6) >> 1; }");
        assert!(result.ok, "expected success, got {:?}", result.errors);
    }

    // -- helpers -----------------------------------------------------------

    /// Assert the checker refuses `src` and that the FIRST diagnostic carries
    /// the NIB00 catalogue id the reference interpreter gives.
    fn assert_refused(src: &str, id: &str) {
        let result = check_source(src);
        assert!(!result.ok, "expected {id} for {src}, but it was accepted");
        assert!(
            result
                .errors
                .first()
                .is_some_and(|e| e.message.contains(id)),
            "expected {id} for {src}, got {:?}",
            result.errors
        );
    }

    fn assert_accepted(src: &str) {
        let result = check_source(src);
        assert!(result.ok, "{src}: {:?}", result.errors);
    }

    // -- finding: literals take their sibling's type (NIB00 N1) -------------

    #[test]
    fn a_literal_takes_its_sibling_type_under_a_comparison() {
        let f = "fn f() -> u8 { return 1; } ";
        for body in [
            "if f() + 1 == 2 { return 1; } return 0;",
            "if 1 + f() == 2 { return 1; } return 0;",
            "if f() << 1 == 2 { return 1; } return 0;",
            "let b: bool = f() == 1; if b { return 1; } return 0;",
            "let b: bool = f() + 200 == 201; if b { return 1; } return 0;",
            "let x: u8 = 144; if x == f() + f() { return 1; } return 0;",
            "if 4 == f() + 10 { return 1; } return 0;",
            "let x: u4 = 0; if x == 15 + 1 { return 1; } return 0;", // #21503
            "let x: u8 = 15; if x < ~0 { return 1; } return 0;",     // #21504
        ] {
            // (the u4 / ~0 programs do not call `f`; it is simply unused)
            assert_accepted(&format!("{f}fn main() -> u8 {{ {body} }}"));
        }
        assert_accepted("fn t() -> bool { return 1 < 2; } fn main() -> u8 { return 0; }");
    }

    /// #21479 (NIB00 N5): a comparison is a `bool` whatever its operand type, so
    /// storing one in a `bool` binding is accepted for `u4` and `u8` operands
    /// alike, and storing it in the operand type is refused.
    #[test]
    fn a_comparison_of_u4_or_u8_operands_is_typed_bool() {
        for ty in ["u4", "u8"] {
            for op in ["==", "!=", "<", ">", "<=", ">="] {
                assert_accepted(&format!(
                    "fn main() -> u8 {{ let x: {ty} = 3; let y: {ty} = 5; \
                     let b: bool = x {op} y; if b {{ return 1; }} return 0; }}"
                ));
                assert_refused(
                    &format!(
                        "fn main() {{ let x: {ty} = 3; let y: {ty} = 5; let r: {ty} = x {op} y; }}"
                    ),
                    "nib.E02-type-mismatch",
                );
            }
        }
    }

    /// #21479 (NIB00 N1): `true` and `false` are `bool` primaries in every
    /// expression position.
    #[test]
    fn true_and_false_are_bool_primaries_everywhere() {
        for src in [
            "fn main() -> u8 { if true { return 1; } return 0; }",
            "fn main() { let b: bool = true; }",
            "fn f(b: bool) -> u8 { if b { return 1; } return 0; } fn main() -> u8 { return f(false); }",
            "fn main() -> bool { return true; }",
            "fn main() -> u8 { if !!true { return 1; } return 0; }",
            "const T: bool = true; fn main() -> u8 { if T { return 1; } return 0; }",
        ] {
            assert_accepted(src);
        }
        assert_refused("fn main() { let b: u8 = true; }", "nib.E02-type-mismatch");
    }

    #[test]
    fn a_comparison_has_type_bool() {
        assert_accepted("fn main() { let a: u8 = 1; let b: bool = a == 1; }");
        // `let r: u4 = x == y` is E02: the comparison is a bool, not its operand type.
        assert_refused(
            "fn main() { let x: u4 = 0; let y: u4 = 0; let r: u4 = x == y; }",
            "nib.E02-type-mismatch",
        );
        assert_refused(
            "fn main() -> u8 { let a: u8 = 1; return a == 1; }",
            "nib.E05-return-type",
        );
    }

    #[test]
    fn operator_chains_of_any_length_are_typed_step_by_step() {
        // #21519: `a + b + c` used to look at the first two operands only.
        assert_accepted(
            "fn main() { let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; let d: u8 = 4; let r: u8 = a + b + c + d; }",
        );
        // A later operand of the wrong type is now seen.
        assert_refused(
            "fn main() { let a: u8 = 1; let b: u8 = 2; let c: u4 = 3; let r: u8 = a + b + c; }",
            "nib.E02-type-mismatch",
        );
        assert_accepted("fn main() { let a: u8 = 5; let r: u8 = 1 - 2 + a; }");
        // && / || / bitwise chains check every operand.
        assert_refused(
            "fn main() { let a: bool = true; let r: bool = a && a && 1; }",
            "nib.E03-operator-type",
        );
    }

    #[test]
    fn two_literal_operands_of_a_comparison_default_to_u8() {
        // N1 rule 3: neither literal types the other, both are u8.
        assert_accepted("fn main() { let b: bool = 200 == 200; }");
        assert_refused("fn main() { let a: u4 = 16; }", "nib.E01-literal-range");
    }

    #[test]
    fn literal_range_and_operator_domains_are_refused() {
        assert_refused(
            "fn main() { let x: u4 = 0; if x == 16 { } }",
            "nib.E01-literal-range",
        );
        assert_refused(
            "fn main() { let a: bcd = 5; let b: bcd = a - 1; }",
            "nib.E03-operator-type",
        );
        assert_refused("fn main() { let b: bcd = ~0; }", "nib.E03-operator-type");
        assert_refused(
            "fn main() { let t: bool = true; let u: u8 = t + 1; }",
            "nib.E03-operator-type",
        );
        assert_refused(
            "fn main() { let t: bool = true; if t == 1 { } }",
            "nib.E02-type-mismatch",
        );
        assert_refused("fn main() { if 1 + 1 { } }", "nib.E04-condition-not-bool");
        assert_refused(
            "fn f() -> bool { return 1; } fn main() {}",
            "nib.E05-return-type",
        );
    }

    // -- finding 5: E12, a local that shadows a function --------------------

    #[test]
    fn a_local_may_not_shadow_a_function_name() {
        let f = "fn f(n: u8) -> u8 { return n; } ";
        assert_refused(
            &format!("{f}fn main() -> u8 {{ let f: u4 = 3; return f(200) + 100; }}"),
            "nib.E12-duplicate-local",
        );
        assert_refused(
            &format!("{f}fn g(f: u8) -> u8 {{ return f; }} fn main() -> u8 {{ return 0; }}"),
            "nib.E12-duplicate-local",
        );
        assert_refused(
            &format!("{f}fn main() -> u8 {{ for f: u8 in 0..3 {{ }} return 0; }}"),
            "nib.E12-duplicate-local",
        );
    }

    // -- finding 6: calls (E07, E08, E10, E22, E23) --------------------------

    #[test]
    fn a_call_with_the_wrong_number_of_arguments_is_refused() {
        let f = "fn f(n: u8) -> u8 { return n; } ";
        assert_refused(
            &format!("{f}fn main() -> u8 {{ return f(1, 2); }}"),
            "nib.E07-arity",
        );
        assert_refused(
            &format!("{f}fn main() -> u8 {{ return f(); }}"),
            "nib.E07-arity",
        );
        assert_accepted(&format!("{f}fn main() -> u8 {{ return f(1); }}"));
    }

    #[test]
    fn a_call_argument_must_have_the_parameter_type() {
        assert_refused(
            "fn f(n: bool) -> u8 { return 1; } fn main() -> u8 { return f(1 + 1); }",
            "nib.E08-arg-type",
        );
        assert_refused(
            "fn f(n: u4) -> u8 { return 1; } fn main() -> u8 { let x: u8 = 3; return f(x); }",
            "nib.E08-arg-type",
        );
        // A literal argument takes the parameter type, so range is E01.
        assert_refused(
            "fn f(n: u4) -> u8 { return 1; } fn main() -> u8 { return f(300); }",
            "nib.E01-literal-range",
        );
        assert_accepted("fn f(n: u8) -> u8 { return n; } fn main() -> u8 { return f(3 - 5); }");
    }

    #[test]
    fn an_unknown_callee_is_refused() {
        assert_refused(
            "fn main() -> u8 { return g(1); }",
            "nib.E10-unknown-function",
        );
        assert_refused(
            "const K: u8 = 1; fn main() -> u8 { return K(1); }",
            "nib.E10-unknown-function",
        );
    }

    #[test]
    fn main_cannot_be_called() {
        assert_refused("fn main() -> u8 { return main(); }", "nib.E22-call-main");
    }

    #[test]
    fn a_void_call_has_no_value() {
        assert_refused(
            "fn v() { } fn main() -> u8 { return v() + 1; }",
            "nib.E23-void-value",
        );
        assert_refused(
            "fn v() { } fn main() -> u8 { let x: u8 = v(); return x; }",
            "nib.E23-void-value",
        );
        // As a statement a void call is fine.
        assert_accepted("fn v() { } fn main() -> u8 { v(); return 0; }");
    }

    #[test]
    fn recorded_types_include_calls_and_comparison_chains() {
        let result = check_source(
            "fn f() -> u8 { return 1; } fn main() -> u8 { if f() + 1 == 2 { return 1; } return 0; }",
        );
        assert!(result.ok, "{:?}", result.errors);
        // Every `add_expr` with an operator is a u8; the `eq_expr` is a bool.
        fn walk(
            n: &GrammarASTNode,
            types: &HashMap<usize, NibType>,
            out: &mut Vec<(String, NibType)>,
        ) {
            if matches!(n.rule_name.as_str(), "add_expr" | "eq_expr")
                && n.children
                    .iter()
                    .any(|c| matches!(c, ASTNodeOrToken::Token(_)))
            {
                out.push((n.rule_name.clone(), types[&node_key(n)].clone()));
            }
            for c in child_nodes(n) {
                walk(c, types, out);
            }
        }
        let mut found = Vec::new();
        walk(&result.typed_ast.root, &result.typed_ast.types, &mut found);
        assert!(
            found.contains(&("add_expr".to_string(), NibType::U8)),
            "{found:?}"
        );
        assert!(
            found.contains(&("eq_expr".to_string(), NibType::Bool)),
            "{found:?}"
        );
    }

    // -- finding: initialisers are checked for constness first (N9) ---------

    #[test]
    fn a_call_or_non_const_name_in_an_initialiser_is_e24() {
        let m = " fn main() -> u8 { return 0; }";
        for src in [
            "static a: u8 = 1; static b: u8 = a;",
            "fn f() -> u8 { return 1; } static a: u8 = f();",
            "static a: u8 = main();",
            "static a: u8 = nosuch();",
            "static a: u8 = 1; static b: u8 = a + 1;",
            "fn v() { } static a: u8 = v();",
            "fn k(x: u8) -> u8 { return x; } const K: u8 = k();",
            "fn k(x: u8) -> u8 { return x; } static a: u8 = k(1, 2);",
            "const K: u8 = L; const L: u8 = 1;",
            "static s: bool = true; const K: bool = s;",
        ] {
            assert_refused(&format!("{src}{m}"), "nib.E24-nonconst-init");
        }
        // Earlier consts are fine, in expressions and as operands.
        assert_accepted(&format!(
            "const A: u8 = 1; const B: u8 = A + 1; static s: u8 = B + A;{m}"
        ));
    }

    #[test]
    fn a_name_that_resolves_to_nothing_in_an_initialiser_is_e09() {
        // N9: "A bare name that resolves to nothing is nib.E09-unknown-name".
        assert_refused(
            "static b: u8 = a + 1; fn main() -> u8 { return 0; }",
            "nib.E09-unknown-name",
        );
    }

    #[test]
    fn constness_is_checked_before_the_type_of_an_initialiser() {
        // E24 wins over E02 / E01 / E22 / E10 / E23 / E07 in the same initialiser.
        assert_refused(
            "static a: bool = main(); fn main() -> u8 { return 0; }",
            "nib.E24-nonconst-init",
        );
        assert_refused(
            "static s: u8 = 1; static a: u4 = s + 300; fn main() -> u8 { return 0; }",
            "nib.E24-nonconst-init",
        );
        // A constant initialiser of the wrong type is still E02.
        assert_refused(
            "const K: u8 = true; fn main() -> u8 { return 0; }",
            "nib.E02-type-mismatch",
        );
    }

    // -- finding: exact ids for return / for / reserved words ---------------

    #[test]
    fn a_value_returned_from_a_void_function_is_e05_not_range_checked() {
        let m = " fn main() -> u8 { return 0; }";
        assert_refused(
            &format!("fn f() {{ return 300; }}{m}"),
            "nib.E05-return-type",
        );
        assert_refused(&format!("fn f() {{ return 3; }}{m}"), "nib.E05-return-type");
        assert_refused(
            &format!("fn f() {{ return true; }}{m}"),
            "nib.E05-return-type",
        );
        assert_refused(
            &format!("fn f(a: u8) {{ return a; }}{m}"),
            "nib.E05-return-type",
        );
        // E23, not E05, for a void call (N1 / N10).
        assert_refused(
            &format!("fn g() {{ }} fn f() {{ return g(); }}{m}"),
            "nib.E23-void-value",
        );
    }

    #[test]
    fn a_bool_loop_variable_is_e19_and_its_bounds_are_not_checked() {
        let m = " return 0; }";
        assert_refused(
            &format!("fn main() -> u8 {{ for i: bool in 0..1 {{ }} {m}"),
            "nib.E19-for-var-type",
        );
        assert_refused(
            &format!("fn main() -> u8 {{ for i: bool in false..true {{ }} {m}"),
            "nib.E19-for-var-type",
        );
        assert_accepted(&format!("fn main() -> u8 {{ for i: u4 in 0..3 {{ }} {m}"));
    }

    #[test]
    fn break_continue_and_type_names_are_reserved_e26() {
        for body in [
            "for i: u8 in 0..3 { break; } return 0;",
            "for i: u8 in 0..3 { continue; } return 0;",
            "break; return 0;",
        ] {
            assert_refused(&format!("fn main() -> u8 {{ {body} }}"), "nib.E26-syntax");
        }
        assert_refused(
            "fn main() -> u8 { let break: u8 = 1; return 0; }",
            "nib.E26-syntax",
        );
        assert_refused(
            "const K: u8 = break; fn main() -> u8 { return 0; }",
            "nib.E26-syntax",
        );
    }

    /// N15 covers *declared* names too, even ones nothing refers to: the
    /// round-3 review found `fn bool() { }`, `const bcd: u8 = 1;` and
    /// `static break: u8 = 1;` accepted because the three top-level
    /// collectors never asked.  Every reserved word in every top-level
    /// position, plus near-misses that stay legal.
    #[test]
    fn reserved_words_are_refused_as_top_level_declaration_names() {
        let m = "fn main() -> u8 { return 0; }";
        for word in ["break", "continue", "u4", "u8", "bcd", "bool"] {
            for decl in [
                format!("fn {word}() {{ }}"),
                format!("const {word}: u8 = 1;"),
                format!("static {word}: u8 = 1;"),
            ] {
                assert_refused(&format!("{decl} {m}"), "nib.E26-syntax");
            }
        }
        for word in ["breaker", "u8x", "boolean", "bcd2", "U8"] {
            assert_accepted(&format!(
                "fn {word}() {{ }} const {word}_k: u8 = 1; static {word}_s: u8 = 1; {m}"
            ));
        }
    }

    // ------------------------------------------------------------------
    // #21481: the program-level rule families (each cites its NIB00 rule).
    // The full audit table is `tests/refusals.rs`; these pin the internals.
    // ------------------------------------------------------------------

    /// N2-N5: every binary operator types on numbers (so none is silently
    /// unknown), and the comparison results are `bool`.
    #[test]
    fn every_binary_operator_is_typed() {
        assert_accepted(
            "fn main() -> u8 { let a: u8 = 1; let b: bool = a != 2; \
             let c: bool = a <= 2 || a >= 3; let d: u8 = a +? 1; \
             let e: u8 = a | 2; let f: u8 = a ^ 3; return f; }",
        );
    }

    /// N1: a hex literal is range-checked like a decimal one.
    #[test]
    fn hex_literals_are_range_checked() {
        assert_accepted("fn main() -> u8 { let a: u8 = 0xFF; return a; }");
        assert_refused(
            "fn main() -> u8 { let a: u8 = 0x100; return a; }",
            "nib.E01-literal-range",
        );
    }

    /// An erroneous operand of `~` stays quiet downstream (one violation, one id).
    #[test]
    fn a_refused_operand_of_not_is_not_reported_twice() {
        assert_refused(
            "fn main() -> u8 { let b: u8 = ~zz; return b; }",
            "nib.E09-unknown-name",
        );
    }

    fn root_of(src: &str) -> GrammarASTNode {
        coding_adventures_nib_parser::parse_nib(src).expect("parses")
    }

    /// `check` takes a tree a caller parsed itself.  The declarations may be
    /// wrapped in `top_decl` (what the grammar builds) or bare; both are read.
    #[test]
    fn bare_declarations_are_read_like_wrapped_ones() {
        let mut root =
            root_of("const K: u8 = 1; static s: u8 = 2; fn main() -> u8 { return K + s; }");
        for child in &mut root.children {
            if let ASTNodeOrToken::Node(node) = child {
                if node.rule_name == "top_decl" {
                    let inner = child_nodes(node)[0].clone();
                    *node = inner;
                }
            }
        }
        let result = check(root);
        assert!(result.ok, "{:?}", result.errors);
    }

    /// The same, for the refusals that walk the declarations.
    #[test]
    fn bare_declarations_are_refused_like_wrapped_ones() {
        let mut root = root_of("static s: u8 = 1; static s: u8 = 2; fn main() -> u8 { return 0; }");
        for child in &mut root.children {
            if let ASTNodeOrToken::Node(node) = child {
                let inner = child_nodes(node)[0].clone();
                *node = inner;
            }
        }
        let result = check(root);
        assert!(result.errors[0].message.starts_with("nib.E11"));
    }

    /// A tree the grammar could never build is refused with a diagnostic, never
    /// a panic (the checker is public and takes any `GrammarASTNode`).
    #[test]
    fn malformed_trees_are_diagnostics_not_panics() {
        fn node(rule: &str, children: Vec<ASTNodeOrToken>) -> GrammarASTNode {
            GrammarASTNode {
                rule_name: rule.to_string(),
                children,
                start_line: Some(1),
                start_column: Some(1),
                end_line: None,
                end_column: None,
            }
        }
        fn tok(kind: &str, value: &str) -> ASTNodeOrToken {
            ASTNodeOrToken::Token(Token {
                type_: lexer::token::TokenType::Name,
                value: value.to_string(),
                line: 1,
                column: 1,
                type_name: Some(kind.to_string()),
                flags: None,
                cv: None,
            })
        }
        let n = |rule: &str| ASTNodeOrToken::Node(node(rule, vec![]));
        // A statement body holding each malformed expression in turn.
        let bad_exprs = [
            // an unknown rule with two children
            node("mystery", vec![n("primary"), n("primary")]),
            // operands without the operators between them
            node("add_expr", vec![n("unary_expr"), n("unary_expr")]),
            // an operator the checker has no meaning for
            node(
                "add_expr",
                vec![n("unary_expr"), tok("WAT", "?!"), n("unary_expr")],
            ),
            // a unary with no operand, a primary with nothing in it
            node("unary_expr", vec![]),
            node("primary", vec![]),
        ];
        for bad in bad_exprs {
            let ret = node(
                "return_stmt",
                vec![
                    tok("return", "return"),
                    ASTNodeOrToken::Node(node("expr", vec![ASTNodeOrToken::Node(bad)])),
                ],
            );
            let block = node("block", vec![ASTNodeOrToken::Node(ret)]);
            let func = node(
                "fn_decl",
                vec![
                    tok("fn", "fn"),
                    tok("NAME", "main"),
                    ASTNodeOrToken::Node(block),
                ],
            );
            let root = node("program", vec![ASTNodeOrToken::Node(func)]);
            let result = check(root);
            assert!(!result.ok, "a malformed tree must be refused");
        }
    }

    /// N7: a name declared by a `let` is visible from the END of its statement
    /// to the end of its block, and an inner block restores the outer meaning.
    #[test]
    fn scopes_restore_the_outer_meaning_of_a_name() {
        // `K` is the const outside, a loop variable inside, and the const again after.
        assert_refused(
            "const K: u8 = 1; fn main() -> u8 { for K: u8 in 0..3 { K = 2; } return 0; }",
            "nib.E14-assign-loop-var",
        );
        assert_refused(
            "const K: u8 = 1; fn main() -> u8 { for K: u8 in 0..3 { } K = 2; return 0; }",
            "nib.E13-assign-const",
        );
        assert_refused(
            "fn main() -> u8 { let a: u8 = 1; if a > 0 { let a: u8 = 2; } else { } let a: u8 = 3; return 0; }",
            "nib.E12-duplicate-local",
        );
    }

    /// N10 "missing return": a bare `if` without `else` never counts, and a
    /// `for` never counts; an `else` whose branch does not return does not count.
    #[test]
    fn missing_return_is_syntactic() {
        let m = " fn main() -> u8 { return 0; }";
        assert_refused(
            &format!("fn f(a: u8) -> u8 {{ if a > 1 {{ return 1; }} }}{m}"),
            "nib.E06-missing-return",
        );
        assert_accepted(&format!(
            "fn f(a: u8) -> u8 {{ if a > 1 {{ return 1; }} else {{ return 2; }} }}{m}"
        ));
        assert_accepted(&format!(
            "fn f(a: u8) -> u8 {{ for i: u8 in 0..3 {{ }} return a; }}{m}"
        ));
        // A void function needs no return.
        assert_accepted(&format!("fn f() {{ }}{m}"));
    }

    /// N12: the static budget counts nibbles: `u8` 2, the rest 1.
    #[test]
    fn static_ram_counts_nibbles() {
        let m = " fn main() -> u8 { return 0; }";
        let statics = |count: usize, ty: &str| -> String {
            (0..count)
                .map(|i| format!("static s{i}: {ty} = 0; "))
                .collect::<String>()
                + m
        };
        assert_accepted(&statics(128, "u8"));
        assert_accepted(&statics(256, "u4"));
        assert_accepted(&statics(256, "bcd"));
        assert_refused(&statics(129, "u8"), "nib.E17-static-ram");
        assert_refused(&statics(257, "u4"), "nib.E17-static-ram");
    }
}

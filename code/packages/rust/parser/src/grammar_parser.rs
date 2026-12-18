//! # Grammar-driven parser — parsing any language from a `.grammar` file.
//!
//! The hand-written parser in [`crate::parser`] can only parse one language:
//! our Python subset. If we wanted to parse JavaScript, Ruby, or any other
//! language, we would need to write another parser from scratch.
//!
//! This module takes a different approach: **grammar-driven parsing**. Instead
//! of hard-coding grammar rules as Rust functions, we read the rules from a
//! `.grammar` file (parsed by the `grammar_tools` crate) and use them to
//! drive the parse at runtime.
//!
//! # Extensions for Starlark-like languages
//!
//! This parser supports several extensions beyond basic EBNF interpretation:
//!
//! - **Packrat memoization**: Caches parse results for each (rule, position) pair,
//!   avoiding exponential backtracking. Essential for grammars with ~40 rules.
//!
//! - **Significant newlines**: If the grammar references NEWLINE tokens, they are
//!   treated as significant (not auto-skipped). Otherwise, NEWLINEs are transparent.
//!
//! - **Furthest failure tracking**: When parsing fails, the error message reports
//!   what was expected at the furthest position reached, not just the first failure.
//!
//! - **String-based token matching**: Tokens with a `type_name` field are matched
//!   by their string name, allowing grammars with custom token types beyond the
//!   fixed `TokenType` enum.
//!
//! # How it works
//!
//! 1. A `.grammar` file defines the language's syntax in EBNF notation.
//! 2. The `grammar_tools` crate parses this file into a `ParserGrammar`.
//! 3. This module's `GrammarParser` walks the grammar rule tree while
//!    consuming tokens. Each EBNF element type has a natural interpretation:
//!
//!    | Element       | Strategy                                    |
//!    |---------------|---------------------------------------------|
//!    | Sequence      | Match all children in order (AND)           |
//!    | Alternation   | Try each choice until one matches (OR)      |
//!    | Repetition    | Match zero or more times (loop)             |
//!    | Optional      | Match zero or one time                      |
//!    | Group         | Delegate to inner element                   |
//!    | RuleReference | Recursively parse the named rule            |
//!    | TokenReference| Match if current token has the right type   |
//!    | Literal       | Match if current token has the right value  |
//!    | AdjacencyPredicate | Test the gap before the next token (F11) |
//!    | AutoInsert    | Insert a zero-width token at a line break, closer or end (F11 `@asi`) |

use lexer::token::{
    Token, TokenType, string_to_token_type, TOKEN_PRECEDED_BY_NEWLINE, TOKEN_PRECEDED_BY_SPACE,
    TOKEN_SYNTHETIC,
};
use grammar_tools::parser_grammar::{AdjacencyPredicate, GrammarElement, ParserGrammar};
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

// ===========================================================================
// AST types for grammar-driven parsing
// ===========================================================================

/// A child of a grammar AST node — either a nested node or a raw token.
///
/// `Debug` is hand-written (see [`GrammarASTNode`]); `PartialEq` is derived
/// and defers to the iterative `GrammarASTNode` comparison for nodes.
#[derive(Clone, PartialEq)]
pub enum ASTNodeOrToken {
    /// A nested AST node produced by matching a grammar rule.
    Node(GrammarASTNode),
    /// A raw token that was matched directly (token reference or literal).
    Token(Token),
}

/// A node in the grammar-driven AST.
///
/// Each node corresponds to a successfully matched grammar rule. The
/// `rule_name` says which rule matched, and `children` contains the
/// sub-matches (either deeper rule matches or individual tokens).
///
/// # A tree can be arbitrarily deep, so nothing here may recurse
///
/// `children` is a public field, so a caller (or a frontend that builds its
/// own tree) can hand over a tree 100,000 levels deep without ever calling
/// the parser. Rust's derived `Drop`, `Debug` and `PartialEq` would each
/// spend one native stack frame per level, and a stack overflow is an
/// uncatchable abort, not an `Err`. So all three are written by hand:
///
/// * `Drop` unlinks the tree with a heap-allocated work list (below).
/// * `PartialEq` compares with an explicit stack of node pairs.
/// * `Debug` prints exactly what the derived impl would, but only down to
///   [`DEBUG_MAX_DEPTH`] levels; deeper subtrees print as `GrammarASTNode { .. }`.
///   (Formatting cannot be made iterative without giving up the `{:#?}`
///   pretty form, so it is bounded instead.)
///
/// `Clone` (via [`clone_node_iterative`]), `find_nodes`, `collect_tokens`
/// and `walk_ast` are likewise iterative; see their docs.
pub struct GrammarASTNode {
    pub rule_name: String,
    pub children: Vec<ASTNodeOrToken>,
    /// The 1-based line number where this node's first token appears.
    pub start_line: Option<usize>,
    /// The 1-based column number where this node's first token appears.
    pub start_column: Option<usize>,
    /// The 1-based line number where this node's last token appears.
    pub end_line: Option<usize>,
    /// The 1-based column number where this node's last token appears.
    pub end_column: Option<usize>,
}

impl GrammarASTNode {
    /// Check if this node is a "leaf" — a node with exactly one child that
    /// is a raw token.
    pub fn is_leaf(&self) -> bool {
        if self.children.len() == 1 {
            matches!(&self.children[0], ASTNodeOrToken::Token(_))
        } else {
            false
        }
    }

    /// If this is a leaf node, return a reference to its token.
    pub fn token(&self) -> Option<&Token> {
        if self.is_leaf() {
            match &self.children[0] {
                ASTNodeOrToken::Token(tok) => Some(tok),
                _ => None,
            }
        } else {
            None
        }
    }
}

/// Deepest nesting level [`GrammarASTNode`]'s `Debug` prints in full.
///
/// Measured against a 2 MiB thread stack in a debug build, `{:#?}` (the
/// heavier form, because every level adds an indenting writer) stays well
/// under half the stack at this depth. A tree the engine itself produced is
/// bounded by the caller's `with_max_depth` (the in-repo frontends use 90 to
/// 170), so real output is not truncated in practice.
pub const DEBUG_MAX_DEPTH: usize = 192;

impl Drop for GrammarASTNode {
    /// Free the subtree with a work list instead of recursion.
    ///
    /// The compiler-generated drop glue for a node drops its `children`
    /// vector, which drops each child node, which drops *its* children, one
    /// native stack frame per level: a 100,000-level tree is a stack
    /// overflow. Here a node first moves its children into a local `Vec`,
    /// then repeatedly pops one child; a child that is itself a node hands
    /// *its* children to the same `Vec` (leaving itself childless, so its
    /// own `drop` returns at the fast path below). Stack depth is constant;
    /// the work list lives on the heap and holds at most the nodes not yet
    /// visited.
    ///
    /// ```text
    /// pending = [n1]          pop n1, move its children in -> [n2]
    /// pending = [n2]          pop n2, move its children in -> [n3]
    /// ...                     (n1, n2 ... are now childless: O(1) drop)
    /// ```
    fn drop(&mut self) {
        // Fast path: nothing nested, so the glue that runs after this
        // function (dropping the tokens) cannot recurse.
        if !self.children.iter().any(|c| matches!(c, ASTNodeOrToken::Node(_))) {
            return;
        }
        let mut pending = std::mem::take(&mut self.children);
        while let Some(child) = pending.pop() {
            if let ASTNodeOrToken::Node(mut node) = child {
                pending.append(&mut node.children);
            }
        }
    }
}

impl Clone for GrammarASTNode {
    /// Deep copy without native recursion; see [`clone_node_iterative`].
    fn clone(&self) -> Self {
        clone_node_iterative(self)
    }
}

impl PartialEq for GrammarASTNode {
    /// Structural equality with an explicit stack of node pairs, not
    /// recursion. Same result as the derived impl: every field equal and
    /// children pairwise equal in order.
    fn eq(&self, other: &Self) -> bool {
        let mut pairs: Vec<(&GrammarASTNode, &GrammarASTNode)> = vec![(self, other)];
        while let Some((a, b)) = pairs.pop() {
            if a.rule_name != b.rule_name
                || a.start_line != b.start_line
                || a.start_column != b.start_column
                || a.end_line != b.end_line
                || a.end_column != b.end_column
                || a.children.len() != b.children.len()
            {
                return false;
            }
            for (x, y) in a.children.iter().zip(&b.children) {
                match (x, y) {
                    (ASTNodeOrToken::Token(s), ASTNodeOrToken::Token(t)) => {
                        if s != t {
                            return false;
                        }
                    }
                    (ASTNodeOrToken::Node(s), ASTNodeOrToken::Node(t)) => pairs.push((s, t)),
                    _ => return false,
                }
            }
        }
        true
    }
}

/// `Debug` helper: a node at a known nesting level.
struct NodeAt<'a>(&'a GrammarASTNode, usize);
/// `Debug` helper: a child at a known nesting level.
struct ChildAt<'a>(&'a ASTNodeOrToken, usize);

impl fmt::Debug for NodeAt<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (node, level) = (self.0, self.1);
        if level >= DEBUG_MAX_DEPTH {
            return f.write_str("GrammarASTNode { .. }");
        }
        // Field names and order match the derived impl exactly.
        struct Children<'a>(&'a [ASTNodeOrToken], usize);
        impl fmt::Debug for Children<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_list().entries(self.0.iter().map(|c| ChildAt(c, self.1))).finish()
            }
        }
        f.debug_struct("GrammarASTNode")
            .field("rule_name", &node.rule_name)
            .field("children", &Children(&node.children, level + 1))
            .field("start_line", &node.start_line)
            .field("start_column", &node.start_column)
            .field("end_line", &node.end_line)
            .field("end_column", &node.end_column)
            .finish()
    }
}

impl fmt::Debug for ChildAt<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            ASTNodeOrToken::Node(n) => f.debug_tuple("Node").field(&NodeAt(n, self.1)).finish(),
            ASTNodeOrToken::Token(t) => f.debug_tuple("Token").field(t).finish(),
        }
    }
}

impl fmt::Debug for GrammarASTNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        NodeAt(self, 0).fmt(f)
    }
}

impl fmt::Debug for ASTNodeOrToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        ChildAt(self, 0).fmt(f)
    }
}

// ===========================================================================
// Error type
// ===========================================================================

/// An error encountered during grammar-driven parsing.
#[derive(Debug, Clone)]
pub struct GrammarParseError {
    pub message: String,
    pub token: Token,
    /// Structural marker: true ONLY for the fail-closed recursion-depth
    /// refusal. Never infer this from `message`, which echoes untrusted
    /// source text (`Expected ..., got "<token>"`).
    pub depth_exceeded: bool,
}

impl fmt::Display for GrammarParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Parse error at {}:{}: {}",
            self.token.line, self.token.column, self.message
        )
    }
}

impl GrammarParseError {
    /// True when this error is the fail-closed recursion-depth refusal.
    pub fn is_depth_exceeded(&self) -> bool {
        self.depth_exceeded
    }
}

/// Stable marker text carried by every depth-exhaustion [`GrammarParseError`].
pub const DEPTH_EXCEEDED_MESSAGE: &str = "input nests deeper than the supported limit";

impl std::error::Error for GrammarParseError {}

// ===========================================================================
// Memo entry — packrat memoization cache entry
// ===========================================================================

/// A cached result from parsing a rule at a specific position.
///
/// Packrat memoization stores the result of every (rule, position) attempt
/// so that re-parsing the same rule at the same position is O(1). This is
/// essential for grammars with ~40 rules that would otherwise cause
/// exponential backtracking.
struct MemoEntry {
    /// The matched node, or `None` if the rule failed here. Shared with the
    /// tree being built (see [`BuiltNode`]), so caching it copies a pointer.
    node: Option<Rc<BuiltNode>>,
    /// The position after the match (or where we gave up).
    end_pos: usize,
}

// ===========================================================================
// The tree while it is being built
// ===========================================================================

/// A rule match as the parser holds it *during* the parse.
///
/// Why not build [`GrammarASTNode`]s directly? Because the memo keeps every
/// successful `(rule, position)` result, and a `GrammarASTNode` owns its
/// whole subtree. Caching one meant copying the subtree, and a hit meant
/// copying it again, so each node was stored once for every rule above it
/// that matched: an expression like `x`, wrapped by a dozen precedence rules
/// (`assignment` → `conditional` → … → `primary`), was copied a dozen times,
/// each copy bigger than the last.
///
/// ```text
///   owned nodes (before)                 shared nodes (now)
///
///   memo[assignment] ─▶ assignment        memo[assignment] ──┐
///                        └ conditional                        ▼
///                           └ … └ x       tree ─────────▶ assignment
///   memo[conditional] ─▶ conditional                         └ conditional ◀── memo[conditional]
///                         └ … └ x                               └ … └ x
///   …one copy per level                  one node, several pointers
/// ```
///
/// A 3 MB JavaScript file needed about 30 GB that way. A `BuiltNode` is
/// shared instead (`Rc`): the memo and the parent point at the same node, so
/// a cache store or hit costs a reference count. [`GrammarParser::parse`]
/// converts the finished tree into the public owned form once, at the end.
struct BuiltNode {
    rule_name: Rc<str>,
    children: Vec<Built>,
}

/// A child of a [`BuiltNode`]: the building-time twin of [`ASTNodeOrToken`].
enum Built {
    Node(Rc<BuiltNode>),
    Token(Token),
}

/// A grammar rule as the parser looks it up: shared, so entering a rule
/// does not copy its whole grammar-element tree, and carrying the rule's
/// memo index and its name, ready to share with every node it produces.
struct RuleInfo {
    body: GrammarElement,
    name: Rc<str>,
    index: usize,
}

// ===========================================================================
// Backtracking checkpoints
// ===========================================================================

/// A point in the parse that [`GrammarParser::restore_to`] can roll back
/// to: both the token cursor and how much of the angle-bracket split undo
/// log had been written, captured together so one call undoes both in
/// lockstep.
///
/// Before nested-generic-closer splitting existed, `self.pos` was the only
/// mutable state a failed/abandoned attempt could have touched, so every
/// backtracking site in [`GrammarParser::match_element`] and
/// [`GrammarParser::parse_rule_inner`] restored it alone. Splitting a
/// merged `>>`/`>>>` token mutates `self.tokens` in place, which breaks
/// that assumption — an abandoned attempt (a failed `Alternation` arm, a
/// `Sequence` element that failed after an earlier sibling split a token,
/// a lookahead predicate that must "consume no input") needs to undo the
/// split too, not just rewind the cursor. `undo_len` is what makes that
/// possible: [`GrammarParser::restore_to`] pops
/// [`GrammarParser::split_undo_log`] back down to it, reverting each
/// mutation in reverse order.
#[derive(Clone, Copy)]
struct Checkpoint {
    pos: usize,
    undo_len: usize,
}

// ===========================================================================
// Grammar parser
// ===========================================================================

/// A parser that uses a `ParserGrammar` (from a `.grammar` file) to parse
/// a token stream into a generic AST.
///
/// Includes packrat memoization, significant newline detection, and
/// furthest failure tracking for better error messages.
pub struct GrammarParser {
    tokens: Vec<Token>,
    grammar: ParserGrammar,
    pos: usize,
    /// Each rule by name, with its memo index (see [`RuleInfo`]).
    rules: HashMap<String, Rc<RuleInfo>>,

    /// Whether newlines are significant in this grammar.
    newlines_significant: bool,

    /// Whether any rule contains `@asi`. Only such a grammar can produce
    /// synthetic tokens, so only it pays for the insertion-budget walk
    /// after a successful parse.
    uses_auto_insert: bool,

    /// Packrat memoization cache: `(rule_idx, pos)` -> `MemoEntry`.
    ///
    /// Keyed by a plain `(usize, usize)` tuple, not a `format!`-allocated
    /// string — every memo lookup happens on the hot path (once per rule
    /// attempted at every token position, for every grammar in this repo
    /// built on `GrammarParser`), so allocating and hashing a fresh string
    /// just to look up an already-cached `(rule, pos)` pair was pure
    /// overhead a tuple key avoids entirely (`usize` hashes and compares in
    /// O(1) with no allocation).
    memo: HashMap<(usize, usize), MemoEntry>,

    /// Furthest position reached during parsing.
    furthest_pos: usize,

    /// What was expected at the furthest position.
    furthest_expected: Vec<String>,
    /// Set of `(rule_index, pos)` pairs currently being parsed.
    /// Used to detect and break left recursion: if we try to parse a rule
    /// at a position where we're already inside that same rule (but haven't
    /// cached the result yet), we know it's left recursion and should fail.
    /// Same tuple-key rationale as [`Self::memo`] — no `format!` allocation
    /// needed to test/insert/remove a `(usize, usize)` pair.
    in_progress: std::collections::HashSet<(usize, usize)>,

    /// Undo log for in-place token mutations performed by
    /// `split_angle_bracket_run` (nested-generic `>>`/`>>>` closer
    /// splitting): `(pos, token_that_was_at_pos_before_this_mutation)`,
    /// pushed in chronological order.
    ///
    /// Every other kind of "try, maybe fail, roll back" in this parser
    /// backtracks by restoring `self.pos` alone, because until this log
    /// existed, `self.pos` was the *only* mutable state a failed attempt
    /// could have touched. Angle-bracket splitting breaks that invariant —
    /// it mutates `self.tokens[pos]` in place — so every one of this
    /// engine's existing backtracking sites (`Sequence`, `Alternation`,
    /// `Repetition`, `OneOrMore`, `SeparatedRepetition`, both lookaheads,
    /// and rule-level failure in `parse_rule_inner`) now pairs its
    /// `self.pos` snapshot/restore with a snapshot/restore of this log via
    /// [`Self::checkpoint`]/[`Self::restore_to`], so an abandoned attempt
    /// that triggered a split leaves *no* trace — not in `self.pos`, and
    /// not in `self.tokens` either. Entries are LIFO (a `Vec` used as a
    /// stack), so restoring to an earlier checkpoint correctly unwinds
    /// multiple layered splits at the same position (e.g. `>>>` split
    /// once into `>` + `>>`, then that `>>` split again into `>` + `>`) in
    /// reverse order.
    split_undo_log: Vec<(usize, Token)>,

    /// Pre-parse hooks: transform token list before parsing.
    /// Each hook is a function `Vec<Token> -> Vec<Token>`. Multiple hooks compose left-to-right.
    // Boxed-closure hook list; the type documents the hook signature inline.
    #[allow(clippy::type_complexity)]
    pre_parse_hooks: Vec<Box<dyn Fn(Vec<Token>) -> Vec<Token>>>,

    /// Post-parse hooks: transform AST after parsing.
    /// Each hook is a function `GrammarASTNode -> GrammarASTNode`. Multiple hooks compose left-to-right.
    post_parse_hooks: Vec<Box<dyn Fn(GrammarASTNode) -> GrammarASTNode>>,

    /// When true, emit a `[TRACE]` line to stderr for every rule attempt.
    ///
    /// Trace mode is invaluable when debugging why a grammar does not match
    /// a particular input. Instead of reading the grammar rules and mentally
    /// simulating the parse, you can see exactly which rule was attempted at
    /// which token position and whether it succeeded or failed.
    ///
    /// Example output:
    /// ```text
    /// [TRACE] rule 'expression' at token 0 (Name "x") → match
    /// [TRACE] rule 'term' at token 0 (Name "x") → match
    /// [TRACE] rule 'factor' at token 2 (Plus "+") → fail
    /// ```
    trace: bool,

    /// Current recursion depth of the recursive-descent parse.
    ///
    /// Incremented on entry to [`Self::parse_rule`] and decremented on exit.
    /// Every nested rule reference deepens this counter by one. It exists
    /// purely to bound the *native* call stack: the left-recursion guard
    /// (`in_progress`) bounds left recursion, but does nothing for deep
    /// *right* recursion / nesting like `((((…))))` or `[[[…]]]`, where each
    /// extra layer of brackets is a fresh `(rule, pos)` pair the memo never
    /// short-circuits. Such input recurses once per layer and overflows the
    /// native stack — an *uncatchable* process abort.
    depth: usize,

    /// Maximum permitted recursion depth before [`Self::parse_rule`] bails
    /// out with a recoverable failure instead of recursing deeper.
    ///
    /// See [`DEFAULT_MAX_RULE_DEPTH`] for the rationale behind the value.
    max_depth: usize,

    /// Sticky flag set the first time the depth cap is hit. `parse()` reads
    /// it *unconditionally* (whether or not the entry rule matched) and fails
    /// the whole parse with a [`DEPTH_EXCEEDED_MESSAGE`] [`GrammarParseError`]
    /// (see [`GrammarParseError::is_depth_exceeded`]): depth exhaustion is
    /// fail-closed and can never be masked by a lenient alternative.
    depth_exceeded: bool,

    /// Explicit memo ceiling from [`Self::with_max_memo_entries`]; `None`
    /// means the per-token budget ([`MAX_MEMO_ENTRIES_PER_TOKEN`]).
    memo_limit_override: Option<usize>,

    /// The memo ceiling in force for the current parse (set in `parse()`).
    memo_limit: usize,

    /// Sticky flag set the first time the memo ceiling is hit; `parse()`
    /// then fails closed with [`MEMO_LIMIT_MESSAGE`], like `depth_exceeded`.
    memo_exceeded: bool,

    /// What [`Self::current`] returns for an empty token stream.
    empty_stream_eof: Token,

    /// Per-rule FIRST sets, indexed by rule index, used ONLY when the depth
    /// cap is reached (see [`Self::provable_answer_at_cap`]). `None` for a
    /// rule means "unknown: always refuse"; `Some(leaves)` is a list of
    /// `Literal` / `TokenReference` elements, one of which must match the
    /// current token for the (non-nullable) rule to possibly succeed. Empty
    /// computed lazily on the first cap hit, so uncapped parsers (and capped
    /// parsers that never reach the cap) pay nothing.
    first_sets: Option<Vec<Option<Rc<[GrammarElement]>>>>,
}

/// Default recursion-depth cap for the grammar-driven parser.
///
/// # Why a cap at all
///
/// `parse_rule` recurses through `match_element` back into `parse_rule` for
/// every nested rule reference. Deeply-nested input — `((((…))))`, `[[[…]]]`,
/// or any deep right-recursive rule — therefore recurses once per nesting
/// level. Past a few hundred levels this overflows the *native* thread stack,
/// which on most platforms is an **uncatchable** `SIGSEGV` / stack-overflow
/// abort: it kills the whole process, so a `Result`-returning entry point
/// like [`GrammarParser::parse`] cannot report it. Every SIR frontend
/// (twig / ruby / python / javascript) reaches this parser through its public
/// entry, so a ~300-deep nested literal would crash the host *before* the
/// frontend's own source-level depth checks could fire.
///
/// # Why 128
///
/// This cap has to satisfy two opposing constraints, and 128 threads the
/// needle:
///
/// * **Below the native-overflow point.** Each level of `group`-style nesting
///   pushes several `parse_rule` / `match_element` frames, and those frames
///   are large (token clones, `format!` memo keys, position computation). On a
///   default ~2 MiB thread stack (the stack a default-spawned worker — and the
///   Rust test runner — gets), this implementation overflows somewhere between
///   depth ~192 and ~224 in a debug build; release frames are smaller, so the
///   overflow point only rises. A cap of 128 trips the clean error with a
///   comfortable margin *below* the worst-case (debug) overflow, on the
///   default stack, with no special stack sizing required by callers. This was
///   pinned empirically by binary-searching the cap that still returns `Err`
///   instead of overflowing on a default-stack worker thread.
///
/// * **Above any real program's nesting — for JS-shaped grammars.** In a
///   grammar whose expression rule-chain is shallow (like ECMAScript), each
///   source-nesting level costs only a few `parse_rule` frames, so 128 frames
///   is dozens of source levels — far beyond hand-written JS, which virtually
///   never nests grouping even a few dozen deep. This is why closurec opts into
///   this value: real JS parses identically and the guard fires *only* on
///   pathological, DoS-shaped input.
///
/// # Why this is NOT a safe *global default*
///
/// Rule-chain depth ≠ source-nesting depth. A rich grammar (e.g. Wolfram)
/// spends *dozens* of rule-frames per source-nesting level, so 128 frames is
/// only a handful of real brackets — far too few for legitimate *moderate*
/// nesting. And frontends that already guard themselves on an enlarged stack
/// (python-to-semantic-ir / javascript-to-semantic-ir) rely on their own
/// *lowerer's* depth check firing, which a parser cap would preempt. That is
/// why [`GrammarParser::new`] defaults to *unlimited* and the guard is opt-in
/// per caller — a single global cap cannot be both DoS-safe on the heaviest
/// grammar's default stack *and* generous enough for every grammar's real
/// input.
pub const DEFAULT_MAX_RULE_DEPTH: usize = 128;

/// The largest owned tree a parse may build, per input token (EOF included).
///
/// The packrat memo makes the finished tree a DAG: a node built once can be
/// the child of several parents. [`to_grammar_node`] copies that DAG into
/// owned nodes, one copy per *appearance*, so a node shared `k` times costs
/// `k` copies. For real grammars that is harmless — a node is shared only
/// when an alternative re-uses a memoized sub-parse at the same position, and
/// every node still sits above at least one token or is a short empty
/// wrapper. A grammar that stacks zero-width rules can do far worse:
///
/// ```text
/// z1 = [ X ] ;  z2 = z1 z1 ;  z3 = z2 z2 ;  …  z40 = z39 z39 ;
/// ```
///
/// matches the empty input with 40 distinct shared nodes whose expansion is
/// 2⁴⁰ nodes: the copy would never finish. So [`GrammarParser::parse`] first
/// counts the expanded size ([`expanded_tree_size`], linear in the number
/// of *distinct* nodes) and refuses a tree larger than this many nodes per
/// input token, or [`MAX_TREE_NODES_FLOOR`], whichever is larger.
///
/// Why 64: measured over the test suites of 22 grammar crates (JavaScript,
/// TypeScript, Python, Ruby, Perl, C, Java, C#, Haskell, SQL, Verilog,
/// ALGOL, COBOL, Twig and others; 3,142 parses, inputs up to 100,003
/// tokens), the largest owned tree had 10.3 nodes per input token, and no
/// input over 100 tokens passed 9.5. 64 is a 6× margin over that. It also
/// bounds what a crafted (non-exponential) grammar can make the copy
/// allocate to about 64 owned nodes, a few KiB, per token, while an
/// exponential expansion still fails at once instead of exhausting memory.
pub const MAX_TREE_NODES_PER_TOKEN: usize = 64;

/// The EOF token that stands in for an empty token stream.
fn synthetic_eof() -> Token {
    Token {
        cv: None,
        type_: TokenType::Eof,
        value: String::new(),
        line: 1,
        column: 1,
        type_name: Some("EOF".to_string()),
        flags: None,
    }
}

/// Stable marker text of the memo-ceiling refusal (see
/// [`MAX_MEMO_ENTRIES_PER_TOKEN`]). Test with
/// [`GrammarParser::memo_limit_exceeded`], not by matching this text: the
/// error message of an ordinary syntax error echoes untrusted source text.
pub const MEMO_LIMIT_MESSAGE: &str = "parse memo exceeds the supported limit";

/// The largest packrat memo a parse may build, per input token (EOF
/// included), unless [`GrammarParser::with_max_memo_entries`] says otherwise.
///
/// The memo holds one entry per `(rule, position)` pair tried, so its size
/// is bounded by `rules * tokens` but its *constant* is the grammar's depth:
/// a token that sits under a long precedence chain touches every rule on the
/// chain. Measured on the ES2025 grammar: 8.5 entries per token for call
/// chains, 11.9 for ordinary statements, 20.2 for the worst shape tried
/// (`x = (a);` repeated, every token under the full expression chain); JSON
/// needs 1.2. 128 is a 6x margin over the worst of those, for grammars (such
/// as Wolfram's) that spend more rule layers per token. At that ceiling a
/// million-token input may hold 128 million entries; at roughly 50 bytes or
/// more per hash-table slot that is on the order of 6 GiB or more, instead
/// of the unbounded `rules * tokens`. So the ceiling stops runaway growth
/// but is not a memory budget: a frontend that accepts large untrusted
/// input should set its own with `with_max_memo_entries`, sized to the
/// memory it can spend.
pub const MAX_MEMO_ENTRIES_PER_TOKEN: usize = 128;

/// The smallest memo budget, whatever the input length: a short input
/// against a large grammar legitimately touches many `(rule, position)`
/// pairs per token.
pub const MAX_MEMO_ENTRIES_FLOOR: usize = 1 << 20;

/// The smallest tree budget, whatever the input length: a short input may
/// legitimately produce a tree of a few hundred wrappers (an empty program
/// still has its start rule and its statement-list scaffolding).
pub const MAX_TREE_NODES_FLOOR: usize = 1 << 16;

impl GrammarParser {
    /// Create a new grammar-driven parser (trace disabled).
    pub fn new(tokens: Vec<Token>, grammar: ParserGrammar) -> Self {
        Self::new_with_trace(tokens, grammar, false)
    }

    /// Create a new grammar-driven parser with optional trace mode.
    ///
    /// When `trace` is `true`, every rule attempt emits a `[TRACE]` line to
    /// stderr showing the rule name, the token position, the current token
    /// type and value, and whether the rule matched or failed.
    ///
    /// This is intended for debugging grammar issues. Keep it off in
    /// production because the output can be voluminous.
    ///
    /// # Format
    ///
    /// ```text
    /// [TRACE] rule '<name>' at token <index> (<TYPE> "<value>") → match
    /// [TRACE] rule '<name>' at token <index> (<TYPE> "<value>") → fail
    /// ```
    ///
    /// # Example
    ///
    /// ```rust
    /// use parser::grammar_parser::GrammarParser;
    /// use grammar_tools::parser_grammar::parse_parser_grammar;
    /// use lexer::token::{Token, TokenType};
    ///
    /// let grammar = parse_parser_grammar("value = NUMBER ;").unwrap();
    /// let tokens = vec![
    ///     Token { cv: None, type_: TokenType::Number, value: "42".into(), line: 1, column: 1, type_name: None, flags: None },
    ///     Token { cv: None, type_: TokenType::Eof,    value: "".into(),   line: 1, column: 3, type_name: None, flags: None },
    /// ];
    /// let mut parser = GrammarParser::new_with_trace(tokens, grammar, true);
    /// let result = parser.parse();
    /// assert!(result.is_ok());
    /// ```
    pub fn new_with_trace(tokens: Vec<Token>, grammar: ParserGrammar, trace: bool) -> Self {
        let mut rules = HashMap::new();

        for (i, rule) in grammar.rules.iter().enumerate() {
            rules.insert(
                rule.name.clone(),
                Rc::new(RuleInfo {
                    body: rule.body.clone(),
                    name: Rc::from(rule.name.as_str()),
                    index: i,
                }),
            );
        }

        let newlines_significant = grammar_references_newline(&grammar);
        let uses_auto_insert = grammar_uses_auto_insert(&grammar);

        GrammarParser {
            tokens,
            grammar,
            pos: 0,
            rules,
            newlines_significant,
            uses_auto_insert,
            memo: HashMap::new(),
            furthest_pos: 0,
            furthest_expected: Vec::new(),
            in_progress: std::collections::HashSet::new(),
            split_undo_log: Vec::new(),
            pre_parse_hooks: Vec::new(),
            post_parse_hooks: Vec::new(),
            trace,
            depth: 0,
            // The recursion-depth guard is OPT-IN: `new()` defaults to
            // *unlimited*. A single global default cap is unsound because
            // rule-chain depth ≠ source-nesting depth — a rich grammar (e.g.
            // Wolfram) spends dozens of rule-frames per bracket, so any cap low
            // enough to sit below the native-stack overflow point on the
            // default stack (~200 frames) would reject legitimate *moderate*
            // nesting (40 parens ≈ 1280 frames), and would also preempt
            // frontends that already guard themselves on an enlarged stack
            // (python-to-semantic-ir / javascript-to-semantic-ir run the parse
            // on a big-stack worker and rely on their *lowerer's* own depth
            // check firing). Callers that parse untrusted input on the default
            // stack and want a DoS backstop opt in explicitly with
            // `.with_max_depth(DEFAULT_MAX_RULE_DEPTH)`.
            //
            // (LGE-PARSER-DEPTH decision: kept unbounded. Dozens of in-repo
            // parser crates call `new()` and a finite default would silently
            // reject legitimate input for rich grammars. What had to be fixed
            // is the cap's *semantics*: once set, exhaustion is fail-closed.)
            max_depth: usize::MAX,
            depth_exceeded: false,
            memo_limit_override: None,
            memo_limit: usize::MAX,
            memo_exceeded: false,
            empty_stream_eof: synthetic_eof(),
            first_sets: None,
        }
    }

    /// Override the recursion-depth cap (default [`DEFAULT_MAX_RULE_DEPTH`]).
    ///
    /// Lowering it makes the guard easier to exercise in tests without
    /// building pathologically deep input; raising it is rarely needed since
    /// the default already sits far above any real program's nesting and
    /// below the native-stack overflow point. Returns `self` for chaining.
    pub fn with_max_depth(mut self, max_depth: usize) -> Self {
        self.max_depth = max_depth;
        self
    }

    /// Override the packrat-memo ceiling (default: the per-token budget,
    /// `max(MAX_MEMO_ENTRIES_FLOOR, MAX_MEMO_ENTRIES_PER_TOKEN * (tokens + 1))`).
    ///
    /// # Why the memo needs a ceiling
    ///
    /// The memo holds one entry per distinct `(rule, position)` pair the
    /// parse tries, successes and failures alike. That is at most
    /// `rules * (tokens + 1)` entries, so it is linear in the input, but
    /// the constant is the grammar's size: a 1,000,000-token input against
    /// a 100-rule grammar can legitimately try 10^8 pairs, tens of
    /// gigabytes. Evicting entries is not an option here: a memoised
    /// result stands in for a context-dependent computation (see the
    /// left-recursion and depth-cap notes), so dropping and recomputing one
    /// can change the answer and loses the linear-time guarantee. So the
    /// engine refuses instead: once the table would grow past the ceiling
    /// every new rule attempt fails and `parse()` returns an `Err` whose
    /// message starts with [`MEMO_LIMIT_MESSAGE`] and for which
    /// [`Self::memo_limit_exceeded`] is true. Fail-closed, never a partial
    /// result, never an abort from the allocator.
    ///
    /// The ceiling is checked when a rule attempt starts; rules already in
    /// progress still record their result as they finish, so the table can
    /// pass the ceiling by at most the current rule depth.
    pub fn with_max_memo_entries(mut self, max_entries: usize) -> Self {
        self.memo_limit_override = Some(max_entries);
        self
    }

    /// Number of `(rule, position)` entries currently in the packrat memo.
    pub fn memo_entries(&self) -> usize {
        self.memo.len()
    }

    /// True when the last [`Self::parse`] failed because the memo ceiling
    /// was reached (see [`Self::with_max_memo_entries`]).
    pub fn memo_limit_exceeded(&self) -> bool {
        self.memo_exceeded
    }

    /// Whether newlines are treated as significant tokens in this grammar.
    pub fn is_newlines_significant(&self) -> bool {
        self.newlines_significant
    }

    /// Register a token transform to run before parsing.
    ///
    /// The hook receives the token list and returns a (possibly modified)
    /// token list. Multiple hooks compose left-to-right.
    pub fn add_pre_parse(&mut self, hook: Box<dyn Fn(Vec<Token>) -> Vec<Token>>) {
        self.pre_parse_hooks.push(hook);
    }

    /// Register an AST transform to run after parsing.
    ///
    /// The hook receives the parsed AST root and returns a (possibly modified)
    /// AST. Multiple hooks compose left-to-right.
    pub fn add_post_parse(&mut self, hook: Box<dyn Fn(GrammarASTNode) -> GrammarASTNode>) {
        self.post_parse_hooks.push(hook);
    }

    /// Get the current token without consuming it.
    ///
    /// Past the end the last token stands in (reads clamp, they never index
    /// out of range); an *empty* stream (a constructor argument or a
    /// pre-parse hook may produce one) is read as a lone EOF.
    fn current(&self) -> &Token {
        match self.tokens.get(self.pos).or_else(|| self.tokens.last()) {
            Some(token) => token,
            None => &self.empty_stream_eof,
        }
    }

    /// Record a failed expectation at the current position for error reporting.
    ///
    /// The membership check below compares `expected` against the existing
    /// `&str`s directly (`s.as_str() == expected`) rather than allocating an
    /// `expected.to_string()` up front just to ask "is this already here?" —
    /// this function runs on every failed rule/token attempt across the
    /// whole parse, so the previous `!v.contains(&expected.to_string())`
    /// paid a `String` allocation on every single call, including the
    /// overwhelmingly common case where the expectation was already recorded
    /// and nothing new needs to be pushed at all.
    fn record_failure(&mut self, expected: &str) {
        if self.pos > self.furthest_pos {
            self.furthest_pos = self.pos;
            self.furthest_expected = vec![expected.to_string()];
        } else if self.pos == self.furthest_pos
            && !self.furthest_expected.iter().any(|s| s.as_str() == expected) {
                self.furthest_expected.push(expected.to_string());
            }
    }

    /// Parse the token stream according to the grammar.
    ///
    /// Uses the first rule in the grammar as the entry point (start symbol).
    pub fn parse(&mut self) -> Result<GrammarASTNode, GrammarParseError> {
        // Pre-parse hooks: transform the token list before parsing begins.
        if !self.pre_parse_hooks.is_empty() {
            let mut tokens = std::mem::take(&mut self.tokens);
            for hook in &self.pre_parse_hooks {
                tokens = hook(tokens);
            }
            self.tokens = tokens;
        }
        if self.grammar.rules.is_empty() {
            return Err(GrammarParseError {
                message: "Grammar has no rules".to_string(),
                token: self.current().clone(),
                depth_exceeded: false,
            });
        }

        self.memo_exceeded = false;
        self.memo_limit = self.memo_limit_override.unwrap_or_else(|| {
            self.tokens
                .len()
                .saturating_add(1)
                .saturating_mul(MAX_MEMO_ENTRIES_PER_TOKEN)
                .max(MAX_MEMO_ENTRIES_FLOOR)
        });

        let entry_rule_name = self.grammar.rules[0].name.clone();
        let result = self.parse_rule(&entry_rule_name);

        // FAIL CLOSED on memo exhaustion, for the same reason as the depth
        // cap below: once any rule attempt was refused, a lenient later
        // alternative may have matched a different reading, so no result
        // from this parse can be trusted.
        if self.memo_exceeded {
            return Err(GrammarParseError {
                message: format!("{MEMO_LIMIT_MESSAGE} ({} entries)", self.memo_limit),
                token: self.current().clone(),
                depth_exceeded: false,
            });
        }

        // FAIL CLOSED on depth exhaustion (LGE-PARSER-DEPTH).
        //
        // `parse_rule` turns a depth-cap refusal into an ordinary `None`
        // ("this alternative did not match"). PEG ordered choice then moves on
        // to the *next* alternative -- and a lenient later alternative (or an
        // optional / repetition / negative lookahead that "succeeds" because
        // its operand was refused) can happily match a different, shorter or
        // looser reading of the same input. The entry rule then returns
        // `Some(node)` and, if we only looked at the flag on `None`, the
        // caller would receive `Ok` for a tree the grammar author never meant
        // to accept for this input. An attacker controls nesting depth, so
        // they could steer the parser into that lenient reading (hide a
        // construct from an analyzer, change semantics).
        //
        // So the sticky flag is checked *regardless* of what the entry rule
        // returned: once any refusal has happened, the whole parse is an
        // error. No memoised pre-exhaustion success can leak out either,
        // because we never build a result from a parse that hit the cap.
        if self.depth_exceeded {
            return Err(GrammarParseError {
                message: format!("{DEPTH_EXCEEDED_MESSAGE} ({})", self.max_depth),
                token: self.current().clone(),
                depth_exceeded: true,
            });
        }

        match result {
            None => {
                let tok = self.current().clone();
                if !self.furthest_expected.is_empty() {
                    let expected = self.furthest_expected.join(" or ");
                    let furthest_tok = if self.furthest_pos < self.tokens.len() {
                        self.tokens[self.furthest_pos].clone()
                    } else {
                        tok.clone()
                    };
                    Err(GrammarParseError {
                        message: format!(
                            "Expected {}, got {:?}",
                            expected, furthest_tok.value
                        ),
                        token: furthest_tok,
                        depth_exceeded: false,
                    })
                } else {
                    Err(GrammarParseError {
                        message: "Failed to parse using grammar".to_string(),
                        token: tok,
                        depth_exceeded: false,
                    })
                }
            }
            Some(node) => {
                // Skip trailing newlines.
                while self.pos < self.tokens.len()
                    && self.current().type_ == TokenType::Newline
                {
                    self.pos += 1;
                }

                // Check that we consumed all tokens.
                if self.pos < self.tokens.len()
                    && self.current().type_ != TokenType::Eof
                {
                    let tok = self.current().clone();
                    if !self.furthest_expected.is_empty() && self.furthest_pos > self.pos {
                        let expected = self.furthest_expected.join(" or ");
                        let furthest_tok = if self.furthest_pos < self.tokens.len() {
                            self.tokens[self.furthest_pos].clone()
                        } else {
                            tok.clone()
                        };
                        return Err(GrammarParseError {
                            message: format!(
                                "Expected {}, got {:?}",
                                expected, furthest_tok.value
                            ),
                            token: furthest_tok,
                            depth_exceeded: false,
                        });
                    }
                    return Err(GrammarParseError {
                        message: format!(
                            "Unexpected token: {:?}",
                            tok.value
                        ),
                        token: tok,
                        depth_exceeded: false,
                    });
                }

                self.check_insertion_budget(&node)?;
                // Refuse a tree whose owned copy would be out of proportion
                // to the input before copying it (see
                // `MAX_TREE_NODES_PER_TOKEN`).
                let budget = self
                    .tokens
                    .len()
                    .saturating_add(1)
                    .saturating_mul(MAX_TREE_NODES_PER_TOKEN)
                    .max(MAX_TREE_NODES_FLOOR);
                let size = expanded_tree_size(&node, budget);
                if size > budget {
                    return Err(GrammarParseError {
                        message: format!(
                            "parse tree too large: {size} nodes for {} input tokens (limit {budget})",
                            self.tokens.len()
                        ),
                        // Not `self.current()`: an empty stream has no token
                        // to index.
                        token: self.tokens.last().cloned().unwrap_or_else(|| Token {
                            cv: None,
                            type_: TokenType::Eof,
                            value: String::new(),
                            line: 1,
                            column: 1,
                            type_name: None,
                            flags: None,
                        }),
                        depth_exceeded: false,
                    });
                }

                // Post-parse hooks: transform the AST after parsing completes.
                let mut result = to_grammar_node(&node);
                for hook in &self.post_parse_hooks {
                    result = hook(result);
                }

                Ok(result)
            }
        }
    }

    // =========================================================================
    // Rule parsing (with packrat memoization)
    // =========================================================================

    /// Try to match a named grammar rule.
    ///
    /// This is a thin depth-guarding wrapper around [`Self::parse_rule_inner`],
    /// which holds the actual memoization + left-recursion logic. Every entry
    /// into a (sub-)rule passes through here, so incrementing `depth` on the
    /// way in and decrementing on the way out gives an exact running count of
    /// the *native* recursion depth — regardless of which of the inner
    /// function's several early-return paths is taken.
    ///
    /// If we are already at the cap, we refuse to recurse one level deeper:
    /// we set the sticky `depth_exceeded` flag, record a failure for error
    /// reporting, and return `None`. Returning `None` (a normal parse failure)
    /// rather than panicking keeps the whole thing recoverable — it unwinds
    /// back through the recursive-descent stack exactly like an ordinary
    /// no-match, and `parse()` turns it into a clean `GrammarParseError`.
    fn parse_rule(&mut self, rule_name: &str) -> Option<Rc<BuiltNode>> {
        if self.depth >= self.max_depth {
            // At the cap. Refusing is only *fail-closed* if the refused rule
            // could actually have matched; when the engine can PROVE the
            // rule would fail anyway, answer exactly what an unbounded parse
            // would answer and leave the sticky flag alone. See
            // `provable_answer_at_cap` for the three exact checks.
            if let Some(answer) = self.provable_answer_at_cap(rule_name) {
                return answer;
            }
            // Refuse to descend further. Mark the refusal so `parse()` can
            // emit a precise message, and record a failure at the current
            // position so any surrounding furthest-failure logic stays sane.
            self.depth_exceeded = true;
            self.record_failure("input within the supported nesting limit");
            return None;
        }

        self.depth += 1;
        let result = self.parse_rule_inner(rule_name);
        self.depth -= 1;
        result
    }

    // =========================================================================
    // Provable failure at the depth cap (LGE-PARSER-DEPTH)
    // =========================================================================

    /// Called only when `depth >= max_depth`. Returns `Some(answer)` when
    /// descending is unnecessary because the outcome is already determined
    /// EXACTLY as an unbounded parse would determine it, and `None` when the
    /// refusal must stand (and set the sticky fail-closed flag).
    ///
    /// Fail-closed depth would otherwise be too eager. Consider
    /// `proc_call = NAME "(" [ actual_params ] ")"` on `f()`: the optional
    /// probes `actual_params` at `)`, which descends a dozen frames down an
    /// expression ladder before failing on the first token. At the cap that
    /// probe is refused, and the refusal poisons the whole parse although the
    /// probe could never have matched. Three checks, in this order, make the
    /// refusal exact:
    ///
    /// ```text
    ///   (a) memo hit for (rule, pos)   -> replay the cached result. Sound:
    ///       an entry built from a refusal implies the sticky flag is
    ///       already set, so a hit can never launder an exhaustion.
    ///   (b) (rule, pos) in progress    -> left recursion; the engine's own
    ///       answer is None, which is what parse_rule_inner would return.
    ///   (c) FIRST-set miss             -> the rule is non-nullable, is not on
    ///       or above a prefix-reference cycle, and the current token cannot
    ///       start it: it fails. Plain None (and memoised as a failure).
    /// ```
    ///
    /// Anything else (a token that COULD start the rule, a nullable or
    /// exotic rule) is refused as before. The pre-check never answers "it
    /// would succeed" by itself, only replays a real memoised result or says
    /// "it would fail", so it cannot turn a parse into a different success.
    fn provable_answer_at_cap(&mut self, rule_name: &str) -> Option<Option<Rc<BuiltNode>>> {
        let rule = match self.rules.get(rule_name) {
            Some(rule) => Rc::clone(rule),
            // Unknown rule: parse_rule_inner answers None without recursing.
            None => return Some(None),
        };
        let key = (rule.index, self.pos);
        // (a) memo
        if let Some(entry) = self.memo.get(&key) {
            let node = entry.node.clone();
            self.pos = entry.end_pos;
            return Some(node);
        }
        // (b) left recursion
        if self.in_progress.contains(&key) {
            return Some(None);
        }
        // (c) FIRST set
        if self.first_sets.is_none() {
            self.first_sets = Some(compute_first_sets(&self.grammar));
        }
        let leaves = match self.first_sets.as_ref().and_then(|f| f.get(rule.index)) {
            Some(Some(leaves)) => Rc::clone(leaves),
            _ => return None,
        };
        let checkpoint = self.checkpoint();
        let mut can_start = false;
        for leaf in leaves.iter() {
            // Run the real leaf matchers (newline skipping, the String
            // literal guard, the `>>` split) exactly as the engine would,
            // then put everything back.
            let matched = self.match_element(leaf).is_some();
            self.restore_to(checkpoint);
            if matched {
                can_start = true;
                break;
            }
        }
        if can_start {
            return None;
        }
        self.record_failure(rule_name);
        // Memoise the miss exactly as parse_rule_inner would memoise the
        // failure. Sound because rules on or above a prefix cycle never get a
        // FIRST set (see `compute_first_sets`), so this result does not
        // depend on which ancestors happen to be in progress.
        self.memo.insert(key, MemoEntry { node: None, end_pos: self.pos });
        Some(None)
    }

    // =========================================================================
    // Backtracking checkpoint/restore
    // =========================================================================

    /// Snapshot the current token cursor and angle-bracket-split undo-log
    /// length. Pair with [`Self::restore_to`] at every point this engine
    /// backtracks (a failed `Sequence` element, an abandoned `Alternation`
    /// arm, a lookahead predicate, a failed rule) so an abandoned attempt
    /// undoes everything it touched, not just `self.pos`.
    fn checkpoint(&self) -> Checkpoint {
        Checkpoint { pos: self.pos, undo_len: self.split_undo_log.len() }
    }

    /// Roll back to a [`Checkpoint`]: restores `self.pos` and reverts any
    /// angle-bracket-run token splits performed since the checkpoint was
    /// taken, in reverse (LIFO) order via [`Self::set_token_and_invalidate_memo`]
    /// — so a reverted split gets exactly the same memo-invalidation
    /// treatment a forward split does (see that method's doc comment for
    /// why: an entry memoized *while* the token was in its split state is
    /// just as stale, in the opposite direction, once the split is undone).
    fn restore_to(&mut self, checkpoint: Checkpoint) {
        // Revert every mutated token directly (O(1) each — plain index
        // assignment, no memo scan), tracking the smallest position
        // touched. `HashMap::retain`'s effect is monotonic in its
        // threshold (a smaller `pos` invalidates a superset of what a
        // larger one would), so invalidating once against the *minimum*
        // touched position produces exactly the same result as running
        // `set_token_and_invalidate_memo`'s scan once per popped entry —
        // just in one scan instead of up to `max_depth` of them.
        // `/security-review` (round 3) flagged the naive per-entry-scan
        // version as a real cost multiplier: a single abandoned,
        // deeply-nested-generic attempt could otherwise pay for a full
        // memo-table scan once per layer unwound, not once per backtrack.
        let mut min_touched_pos: Option<usize> = None;
        while self.split_undo_log.len() > checkpoint.undo_len {
            let (pos, original) = self.split_undo_log.pop().expect(
                "loop condition guarantees split_undo_log.len() > checkpoint.undo_len >= 0",
            );
            self.tokens[pos] = original;
            min_touched_pos = Some(min_touched_pos.map_or(pos, |m| m.min(pos)));
        }
        if let Some(pos) = min_touched_pos {
            self.memo.retain(|_, entry| entry.end_pos < pos);
        }
        self.pos = checkpoint.pos;
    }

    /// Overwrite the token at `pos`, and invalidate every memoized rule
    /// result whose completed parse could have read `pos` — used when
    /// performing an angle-bracket split (`match_token_reference`).
    /// `restore_to` needs the same invalidation logic when *undoing* a
    /// split on backtrack, but batches it across however many splits a
    /// single checkpoint unwinds into one memo scan rather than calling
    /// this once per reverted token, so it inlines the equivalent
    /// `retain` call itself instead of reusing this method directly — see
    /// `restore_to`'s own doc comment for why that batching is necessary.
    ///
    /// A rule's own `end_pos` (recorded at the moment its result was
    /// memoized) is normally "the first position this rule's completed
    /// parse did *not* read" — for an ordinary (non-split) match, `end_pos
    /// == pos` means the rule stopped strictly *before* `pos` and is safe
    /// to keep. But an angle-bracket split deliberately does *not* advance
    /// `self.pos` (the whole point is to leave the remainder at the same
    /// index for the next match attempt) — so a rule whose own *last* step
    /// was itself a split has `end_pos == pos`, yet it very much did read
    /// (partially consume) the token at `pos`. `MemoEntry` doesn't track
    /// "did the last step split," so there's no way to tell these two
    /// `end_pos == pos` cases apart from the entry alone — the invalidation
    /// here must treat `end_pos == pos` as "might have," not "didn't."
    ///
    /// **Caught by `/security-review` (round 3)**: an earlier version used
    /// `entry.end_pos <= pos` (keeping `end_pos == pos`), which silently
    /// kept a genuinely stale entry for a split-ending rule — replaying a
    /// two-level nested-generic close (`Map<String, List<Integer>>`) after
    /// a sibling `Alternation` arm (`method_declaration` vs
    /// `field_declaration`) backtracked reused the *inner* `List<Integer>`
    /// closer's cached result without re-splitting the (reverted) merged
    /// token, leaving a dangling `>` the outer `Map<...>` closer's own
    /// fresh split then only partially resolved, corrupting the parse.
    /// `entry.end_pos < pos` (drop on equality too) closes this: it may
    /// occasionally invalidate a few ordinary, unrelated entries that
    /// happen to end exactly at `pos` for other reasons (a pure
    /// performance cost — they simply get correctly recomputed), but never
    /// leaves a split-produced stale entry behind. Cost stays bounded by
    /// how many cached entries actually span `pos` (grammar depth/local
    /// ambiguity in practice), not by total file length — a full
    /// `self.memo.clear()` here was flagged in an earlier `/security-review`
    /// pass as an algorithmic-complexity DoS vector, since the memo table
    /// grows with how much of the file has already been parsed and
    /// ordinary, non-adversarial source can contain many nested-generic
    /// occurrences.
    fn set_token_and_invalidate_memo(&mut self, pos: usize, new_token: Token) {
        self.tokens[pos] = new_token;
        self.memo.retain(|_, entry| entry.end_pos < pos);
    }

    /// Try to match a named grammar rule with memoization. The depth guard
    /// lives in the [`Self::parse_rule`] wrapper; do not call this directly.
    fn parse_rule_inner(&mut self, rule_name: &str) -> Option<Rc<BuiltNode>> {
        let rule = Rc::clone(self.rules.get(rule_name)?);
        let key = (rule.index, self.pos);

        // Check memo cache.
        if let Some(entry) = self.memo.get(&key) {
            let node = entry.node.clone();
            self.pos = entry.end_pos;
            return node;
        }

        // Left-recursion guard: if we're already trying to parse this
        // rule at this position (but haven't finished and cached the
        // result yet), then we've hit left recursion. Return None to
        // break the cycle. This handles grammars with rules like:
        //   primary = ... | primary LBRACKET expression RBRACKET
        // where `primary` appears as the first element of an alternative.
        if !self.in_progress.insert(key) {
            // key was already present — left recursion detected
            return None;
        }

        // Memo ceiling (see `with_max_memo_entries`). Checked here, where a
        // new entry is about to be created, after the memo-hit return above
        // so already-cached work keeps being replayed. `in_progress` has
        // just gained `key`; take it back out before refusing.
        if self.memo.len() >= self.memo_limit {
            self.in_progress.remove(&key);
            self.memo_exceeded = true;
            return None;
        }

        let start_checkpoint = self.checkpoint();
        let start_pos = start_checkpoint.pos;

        // Capture trace info BEFORE mutating self.pos via match_element.
        // We snapshot the token at start_pos so the trace line shows the
        // token the rule is attempting to match at the moment of the attempt.
        let trace_token_info = if self.trace {
            let tok = self
                .tokens
                .get(start_pos)
                .or_else(|| self.tokens.last())
                .unwrap_or(&self.empty_stream_eof);
            // Prefer the string type_name (grammar-driven tokens like "IDENT",
            // "NUMBER") over the enum variant name for readability.
            let type_label = if let Some(ref tn) = tok.type_name {
                tn.clone()
            } else {
                format!("{}", tok.type_)
            };
            Some((start_pos, type_label, tok.value.clone()))
        } else {
            None
        };

        let children = self.match_element(&rule.body);

        // Emit [TRACE] line to stderr now that we know success/failure.
        // The arrow character → (U+2192) mirrors the task spec exactly.
        if let Some((idx, type_label, value)) = trace_token_info {
            let outcome = if children.is_some() { "match" } else { "fail" };
            eprintln!(
                "[TRACE] rule '{}' at token {} ({} \"{}\") \u{2192} {}",
                rule_name, idx, type_label, value, outcome
            );
        }

        // Cache result and remove from in_progress set.
        self.in_progress.remove(&key);
        let node = children.map(|children| {
            Rc::new(BuiltNode {
                rule_name: Rc::clone(&rule.name),
                children,
            })
        });
        self.memo.insert(key, MemoEntry {
            node: node.clone(),
            end_pos: self.pos,
        });

        if node.is_none() {
            self.restore_to(start_checkpoint);
            self.record_failure(rule_name);
        }
        node
    }

    // =========================================================================
    // Element matching
    // =========================================================================

    fn match_element(&mut self, element: &GrammarElement) -> Option<Vec<Built>> {
        let checkpoint = self.checkpoint();

        match element {
            GrammarElement::Sequence { elements } => {
                let mut children = Vec::new();
                for sub in elements {
                    match self.match_element(sub) {
                        Some(mut result) => children.append(&mut result),
                        None => {
                            self.restore_to(checkpoint);
                            return None;
                        }
                    }
                }
                Some(children)
            }

            GrammarElement::Alternation { choices } => {
                for choice in choices {
                    self.restore_to(checkpoint);
                    if let Some(result) = self.match_element(choice) {
                        return Some(result);
                    }
                }
                self.restore_to(checkpoint);
                None
            }

            GrammarElement::Repetition { element: inner } => {
                let mut children = Vec::new();
                loop {
                    let rep_checkpoint = self.checkpoint();
                    match self.match_element(inner) {
                        Some(_) if self.made_no_progress(rep_checkpoint) => {
                            // See `made_no_progress`: stop instead of looping
                            // forever on a body that matched nothing.
                            self.restore_to(rep_checkpoint);
                            break;
                        }
                        Some(mut result) => children.append(&mut result),
                        None => {
                            self.restore_to(rep_checkpoint);
                            break;
                        }
                    }
                }
                Some(children)
            }

            GrammarElement::Optional { element: inner } => {
                match self.match_element(inner) {
                    Some(result) => Some(result),
                    None => Some(Vec::new()),
                }
            }

            GrammarElement::Group { element: inner } => {
                self.match_element(inner)
            }

            GrammarElement::RuleReference { name } => {
                // Is this an uppercase token reference?
                let is_token = name.chars().all(|c| c.is_uppercase() || c == '_');

                if is_token {
                    self.match_token_reference(name)
                } else {
                    match self.parse_rule(name) {
                        Some(node) => Some(vec![Built::Node(node)]),
                        None => {
                            self.restore_to(checkpoint);
                            None
                        }
                    }
                }
            }

            GrammarElement::TokenReference { name } => {
                self.match_token_reference(name)
            }

            GrammarElement::Literal { value } => {
                // Skip insignificant newlines before literal matching.
                if !self.newlines_significant {
                    while self.current().type_ == TokenType::Newline {
                        self.pos += 1;
                    }
                }

                // A `Literal` element matches an OPERATOR/KEYWORD lexeme by
                // its literal spelling -- the trick every grammar comment
                // in this codebase describes as "the parser dispatches by
                // value" for tokens the lexer leaves on a catch-all type
                // (`<`, `<<`, `&&`, `and`, …). But `TokenType::String`
                // carries arbitrary user-supplied STRING-LITERAL CONTENT,
                // not a lexeme — its `value` is whatever text sat between
                // the quotes. Without this guard, a Ruby program containing
                // a string literal whose CONTENT happens to equal an
                // operator spelling (e.g. `foo(1, "*")`, `x = "&&"`) gets
                // that string token silently swallowed by an unrelated
                // `Literal { value: "*" }` element (e.g. the splat marker
                // in `call_arg`'s `[ "*" | "**" | "&" ] expression`),
                // leaving the REST of that rule with nothing to match and
                // producing a confusing parse failure (or, in a
                // panic-on-parse-error caller, a hard crash) for a
                // perfectly ordinary Ruby program. Excluding `String` here
                // is a pure narrowing of what `Literal` can match: no
                // grammar's `Literal` element is ever intended to match
                // arbitrary string-literal content, so this can only fix
                // previously-incorrect matches, never reject a
                // previously-correct one.
                if self.current().type_ != TokenType::String && self.current().value == *value {
                    let tok = self.current().clone();
                    self.pos += 1;
                    Some(vec![Built::Token(tok)])
                } else {
                    self.record_failure(&format!("\"{}\"", value));
                    None
                }
            }

            // ---------------------------------------------------------------
            // Extension: Syntactic predicates (lookahead without consuming)
            // ---------------------------------------------------------------

            GrammarElement::PositiveLookahead { element: inner } => {
                // Succeed if inner element matches, but consume no input --
                // and, symmetrically, leave no trace of any angle-bracket
                // split the inner attempt performed: `restore_to` (not a
                // bare `self.pos = checkpoint.pos`) is what makes "consume
                // no input" actually true, not just true for the cursor.
                let result = self.match_element(inner);
                self.restore_to(checkpoint);
                if result.is_some() { Some(Vec::new()) } else { None }
            }

            GrammarElement::NegativeLookahead { element: inner } => {
                // Succeed if inner element does NOT match, consume no input.
                let result = self.match_element(inner);
                self.restore_to(checkpoint);
                if result.is_none() { Some(Vec::new()) } else { None }
            }

            // ---------------------------------------------------------------
            // Extension: token-adjacency predicates (F11 / LANG84 E6)
            // ---------------------------------------------------------------

            GrammarElement::AdjacencyPredicate { predicate } => {
                // Zero-width, like a lookahead: the cursor never moves, no
                // child is produced, and — also like `&`/`!` — a failure is
                // not recorded as an expectation. The element that would
                // have come next reports its own expectation instead, so
                // error messages and error positions stay as they were.
                if self.adjacency_holds(*predicate) { Some(Vec::new()) } else { None }
            }

            // ---------------------------------------------------------------
            // Extension: automatic insertion, `@asi(T, C…)` (F11)
            // ---------------------------------------------------------------

            GrammarElement::AutoInsert { token, closers } => {
                // Zero-width like a predicate, and like one it records no
                // expectation on failure: in `SEMICOLON | @asi(SEMICOLON, …)`
                // the written alternative has already said what was wanted.
                self.auto_insert(token, closers).map(|tok| vec![Built::Token(tok)])
            }

            // ---------------------------------------------------------------
            // Extension: One-or-more repetition
            // ---------------------------------------------------------------

            GrammarElement::OneOrMore { element: inner } => {
                // Match one required, then zero or more additional.
                let first = self.match_element(inner);
                match first {
                    None => {
                        self.restore_to(checkpoint);
                        None
                    }
                    Some(mut children) => {
                        loop {
                            let rep_checkpoint = self.checkpoint();
                            match self.match_element(inner) {
                                Some(_) if self.made_no_progress(rep_checkpoint) => {
                                    self.restore_to(rep_checkpoint);
                                    break;
                                }
                                Some(mut result) => children.append(&mut result),
                                None => {
                                    self.restore_to(rep_checkpoint);
                                    break;
                                }
                            }
                        }
                        Some(children)
                    }
                }
            }

            // ---------------------------------------------------------------
            // Extension: Separated repetition
            // ---------------------------------------------------------------

            GrammarElement::SeparatedRepetition { element: inner, separator, at_least_one } => {
                // Match: element { separator element }
                // Or with at_least_one=false: [ element { separator element } ]
                let first = self.match_element(inner);
                match first {
                    None => {
                        self.restore_to(checkpoint);
                        if *at_least_one { None } else { Some(Vec::new()) }
                    }
                    Some(mut children) => {
                        loop {
                            let sep_checkpoint = self.checkpoint();
                            let sep = self.match_element(separator);
                            match sep {
                                None => {
                                    self.restore_to(sep_checkpoint);
                                    break;
                                }
                                Some(mut sep_children) => {
                                    let next = self.match_element(inner);
                                    match next {
                                        None => {
                                            self.restore_to(sep_checkpoint);
                                            break;
                                        }
                                        Some(_) if self.made_no_progress(sep_checkpoint) => {
                                            self.restore_to(sep_checkpoint);
                                            break;
                                        }
                                        Some(mut next_children) => {
                                            children.append(&mut sep_children);
                                            children.append(&mut next_children);
                                        }
                                    }
                                }
                            }
                        }
                        Some(children)
                    }
                }
            }
        }
    }

    /// Whether a repetition iteration that just *succeeded* left the parse
    /// exactly where `checkpoint` was: same cursor, and no `>>` split
    /// performed (a split matches a `>` without advancing the cursor, which
    /// is real progress).
    ///
    /// Such an iteration matched nothing, and since matching is a pure
    /// function of the position, every later iteration would do the same:
    /// `{ [ X ] }`, `{ @space_before | X }` or `{ p }` with `p = &X` would
    /// loop forever, and with a memoized rule body would also push a node per
    /// turn until memory runs out. The repetition loops (`{ }`, `{ }+`,
    /// `{ x // sep }`) therefore restore that iteration and stop. Any parse
    /// that terminated before this guard existed never reached this state,
    /// so its result is unchanged; the guard only turns hangs into results.
    fn made_no_progress(&self, checkpoint: Checkpoint) -> bool {
        self.pos == checkpoint.pos && self.split_undo_log.len() == checkpoint.undo_len
    }

    // =========================================================================
    // Token-adjacency predicates (F11)
    // =========================================================================

    /// Find the token the next element would try to match, starting at
    /// `from`, and the gap bits in front of it.
    ///
    /// This mirrors how [`Self::match_token_reference`] and `Literal`
    /// matching find their token: when newlines are insignificant they step
    /// over `NEWLINE` tokens first. A stepped-over `NEWLINE` *is* a line
    /// break before the found token, so it contributes
    /// `PRECEDED_BY_SPACE | PRECEDED_BY_NEWLINE` on top of the token's own
    /// flags. (`GrammarLexer` already sets those bits on the token after a
    /// built-in `NEWLINE`; OR-ing them here keeps the answer right for token
    /// streams from elsewhere too.)
    ///
    /// Past the end of the stream the last token (EOF) stands in, exactly as
    /// [`Self::current`] does. Returns `(index, bits)`.
    fn next_token_gap(&self, from: usize) -> (usize, u32) {
        let mut index = from;
        let mut bits = 0;
        if !self.newlines_significant {
            while index < self.tokens.len() && self.tokens[index].type_ == TokenType::Newline {
                bits |= TOKEN_PRECEDED_BY_SPACE | TOKEN_PRECEDED_BY_NEWLINE;
                index += 1;
            }
        }
        // `get` rather than indexing: an empty stream (possible through a
        // pre-parse hook) reads as "no gap" instead of panicking.
        let last = self.tokens.len().saturating_sub(1);
        let flags = self.tokens.get(index.min(last)).and_then(|t| t.flags).unwrap_or(0);
        (index, bits | flags)
    }

    /// Evaluate an adjacency predicate at the cursor, without moving it.
    ///
    /// ```text
    ///   tokens:  f   -   1          (source `f -1`)
    ///   flags:       S   .
    ///   cursor:      ^
    ///   @space_before        → S on `-`          → true
    ///   @no_space_after_next → nothing on `1`    → true
    /// ```
    ///
    /// Only tokens at and just after the cursor are read, and tokens never
    /// change except through the `>>` split (whose memo invalidation already
    /// covers the split position), so the packrat key `(rule, position)`
    /// still determines every result.
    fn adjacency_holds(&self, predicate: AdjacencyPredicate) -> bool {
        let (next, mut bits) = self.next_token_gap(self.pos);
        if predicate.reads_after_next() {
            bits = self.next_token_gap(next + 1).1;
        }
        predicate.holds(
            bits & TOKEN_PRECEDED_BY_SPACE != 0,
            bits & TOKEN_PRECEDED_BY_NEWLINE != 0,
        )
    }

    // =========================================================================
    // Automatic insertion (F11 `@asi`)
    // =========================================================================

    /// Evaluate `@asi(token, closers…)` at the cursor, without moving it.
    /// Returns the synthetic token to add to the tree, or `None`.
    ///
    /// The three conditions, checked on the token the next element would
    /// see (found exactly as [`Self::adjacency_holds`] finds it):
    ///
    /// ```text
    ///   condition                         example (closers = RBRACE)
    ///   ---------                         -------
    ///   a line break before it            a = 1 ⏎ b = 2       insert before `b`
    ///   it is one of the closers          { a = 1 }           insert before `}`
    ///   the input has ended               a = 1               insert before EOF
    ///   none of these                     a = 1 b = 2         no insertion
    /// ```
    ///
    /// Like the predicates, this reads only the token stream at the cursor,
    /// so the packrat key `(rule, position)` still determines the result.
    fn auto_insert(&self, token: &str, closers: &[String]) -> Option<Token> {
        let (next, bits) = self.next_token_gap(self.pos);
        let next_token = self.tokens.get(next.min(self.tokens.len().saturating_sub(1)));
        let at_end = next >= self.tokens.len() || next_token.is_some_and(|t| t.type_ == TokenType::Eof);
        // In a newline-significant grammar the NEWLINE token is not stepped
        // over, so a NEWLINE *as* the next token is the line break.
        let line_break = bits & TOKEN_PRECEDED_BY_NEWLINE != 0
            || next_token.is_some_and(|t| t.type_ == TokenType::Newline);
        let closer = next_token
            .is_some_and(|t| closers.iter().any(|name| token_has_type(t, name)));
        if !(line_break || closer || at_end) {
            return None;
        }
        // The type fields a `GrammarLexer` gives a `token` token: a built-in
        // `TokenType` when the name has one, else `Name` plus the name.
        let type_ = string_to_token_type(token);
        let type_name = (type_ == TokenType::Name && token != "NAME").then(|| token.to_string());
        let (line, column) = next_token.map_or((1, 1), |t| (t.line, t.column));
        Some(Token {
            type_,
            value: String::new(),
            line,
            column,
            type_name,
            flags: Some(TOKEN_SYNTHETIC),
            // No source bytes, so no correlation-vector origin.
            cv: None,
        })
    }

    /// The F11 budget: the finished tree may hold at most one synthetic
    /// token per token of the input (EOF included). Counted on the shared
    /// `BuiltNode` tree before it is copied out, with one count per node
    /// (a memoized zero-width node can appear more than once), so the check
    /// itself is linear in the number of distinct nodes.
    fn check_insertion_budget(&self, root: &Rc<BuiltNode>) -> Result<(), GrammarParseError> {
        if !self.uses_auto_insert {
            return Ok(());
        }
        let synthetic = count_synthetic(root);
        if synthetic > self.tokens.len() {
            return Err(GrammarParseError {
                message: format!(
                    "automatic insertion budget exceeded: {} synthetic tokens for {} input tokens",
                    synthetic,
                    self.tokens.len()
                ),
                // Not `self.current()`: a hook may hand the parser an empty
                // stream (no EOF), and an insertion at its end must still
                // report an error rather than index past the end.
                token: self.tokens.last().cloned().unwrap_or_else(|| Token {
                    cv: None,
                    type_: TokenType::Eof,
                    value: String::new(),
                    line: 1,
                    column: 1,
                    type_name: None,
                    flags: None,
                }),
                depth_exceeded: false,
            });
        }
        Ok(())
    }

    // =========================================================================
    // Token reference matching
    // =========================================================================

    /// Match a token reference, handling string-based type names and
    /// newline skipping.
    fn match_token_reference(&mut self, expected_type: &str) -> Option<Vec<Built>> {
        // Skip newlines when matching non-NEWLINE tokens (if insignificant).
        if !self.newlines_significant && expected_type != "NEWLINE" {
            while self.current().type_ == TokenType::Newline {
                self.pos += 1;
            }
        }

        let token = self.current();

        // First, check string-based type_name for custom token types.
        if let Some(ref type_name) = token.type_name {
            if type_name == expected_type {
                let tok = token.clone();
                self.pos += 1;
                return Some(vec![Built::Token(tok)]);
            }
            // Contextual token-splitting for nested generic-argument-list
            // closers (`Map<String, List<Integer>>`, `Box<Box<Box<T>>>`)
            // — see `split_angle_bracket_run`'s own doc comment for the
            // full rationale. Only reached when the exact-match check
            // above already failed, and only fires for the specific
            // (expected "GREATER_THAN", actual "RIGHT_SHIFT"/
            // "UNSIGNED_RIGHT_SHIFT") pairing, so grammars that don't use
            // this exact C-family token-naming convention (the vast
            // majority of grammars this shared engine also serves) never
            // take this branch at all.
            // `self.pos < self.tokens.len()` guards a real, if currently
            // latent, panic (`/security-review` round 3): once `self.pos`
            // runs past the end of the token stream, `current()` (just
            // above) falls back to *reading* `tokens[len - 1]` without
            // moving `self.pos` there — but a split needs to *write* the
            // remainder back to wherever `token` actually lives, and
            // `self.tokens[self.pos]` indexing with the raw, out-of-range
            // `self.pos` would panic. This repo's own Java/C# pipelines
            // always append a trailing EOF token (never itself
            // `RIGHT_SHIFT`/`UNSIGNED_RIGHT_SHIFT`-shaped) before
            // `self.pos` could run this far, so the guard is never
            // observed to fire today — but `GrammarParser` is a public,
            // reusable engine with no enforced "must end in EOF"
            // precondition (and exposes `add_pre_parse` hooks that could
            // truncate the token list), so this is real hardening against
            // misuse of that public surface, not dead code. Splitting a
            // token you're not genuinely positioned at doesn't make sense
            // anyway — there's nothing wrong with simply not matching here.
            if self.pos < self.tokens.len() {
                if let Some((consumed, remainder)) = split_angle_bracket_run(token, expected_type) {
                    let split_pos = self.pos;
                    let original = token.clone();
                    // Record the pre-split token so a backtrack that
                    // abandons whatever is currently being attempted can
                    // undo this mutation via `restore_to` — see
                    // `split_undo_log`'s own doc comment. Without this, a
                    // failed `Alternation` arm or a lookahead predicate
                    // that triggers a split would leave the mutated
                    // (shorter) token behind for a sibling attempt that
                    // expects the original merged `>>`/`>>>` shape,
                    // silently corrupting an otherwise-unrelated parse.
                    self.split_undo_log.push((split_pos, original));
                    self.set_token_and_invalidate_memo(split_pos, remainder);
                    return Some(vec![Built::Token(consumed)]);
                }
            }
        }

        // Fall back to enum-based matching.
        let expected = string_to_token_type(expected_type);

        // If the expected type maps to `Name`, the token grammar's
        // string-based `type_name` is the source of truth — the legacy
        // `type_: Name` enum value is only a fallback for builtin
        // identifiers that don't carry a custom `type_name`.  Two cases:
        //
        //   - `expected_type == "NAME"`: the grammar wants a *bare*
        //     name token (no custom type_name).  Reject tokens whose
        //     `type_name` is set — e.g. a QUOTE token (whose type_ is
        //     Name only because string_to_token_type("QUOTE") falls
        //     back to Name) must not satisfy a NAME reference.
        //
        //   - `expected_type` is some custom Name-based type
        //     (`AT_KEYWORD`, `VARIABLE`, `IDENT`, …): the type_name
        //     check above has already covered the success case, so if
        //     we got here, this token's type_name doesn't match — even
        //     a `type_name: None` bare-Name token shouldn't be
        //     coerced into a custom type, because that would let
        //     unrelated grammars cross-pollute (e.g. an IDENT match
        //     accepting a VARIABLE token).
        //
        // The original behaviour allowed bare-Name tokens to match any
        // custom Name-based type, which was a footgun: it caused
        // languages with both NAME and a sibling Name-typed token (like
        // Twig's `QUOTE = "'"`) to misclassify atoms.  See twig-parser
        // tests for the regression that motivated this tightening.
        if expected == TokenType::Name {
            if expected_type == "NAME" {
                if token.type_name.is_some() {
                    self.record_failure(expected_type);
                    return None;
                }
            } else {
                // Custom Name-based reference; the type_name check at
                // the top of this function is the only path to success.
                self.record_failure(expected_type);
                return None;
            }
        }

        if token.type_ == expected {
            let tok = token.clone();
            self.pos += 1;
            Some(vec![Built::Token(tok)])
        } else {
            self.record_failure(expected_type);
            None
        }
    }
}

// ===========================================================================
// Token type tests and synthetic-token counting (F11 `@asi`)
// ===========================================================================

/// Whether `token` would match the token reference `name`. The same
/// decision [`GrammarParser::match_token_reference`] makes, without its side
/// effects (no `>>` split, no recorded expectation): `type_name` first, then
/// the built-in `TokenType`, where a bare `NAME` matches only a name token
/// with no custom `type_name`.
fn token_has_type(token: &Token, name: &str) -> bool {
    if token.type_name.as_deref() == Some(name) {
        return true;
    }
    match string_to_token_type(name) {
        TokenType::Name => name == "NAME" && token.type_name.is_none() && token.type_ == TokenType::Name,
        expected => token.type_ == expected,
    }
}

/// Whether a token is one a `@asi` element inserted.
fn is_synthetic(token: &Token) -> bool {
    token.flags.unwrap_or(0) & TOKEN_SYNTHETIC != 0
}

/// The number of synthetic tokens in the tree under `root`, counting a node
/// that appears several times once per appearance (as the copied-out tree
/// will hold it). Each distinct node is visited once: its count is cached by
/// address, and children are finished before their parent, on an explicit
/// stack so a deep tree cannot overflow the call stack.
fn count_synthetic(root: &Rc<BuiltNode>) -> usize {
    let mut counts: HashMap<*const BuiltNode, usize> = HashMap::new();
    let mut stack: Vec<(Rc<BuiltNode>, bool)> = vec![(Rc::clone(root), false)];
    while let Some((node, children_done)) = stack.pop() {
        let key = Rc::as_ptr(&node);
        if counts.contains_key(&key) {
            continue;
        }
        if !children_done {
            stack.push((Rc::clone(&node), true));
            for child in &node.children {
                if let Built::Node(inner) = child {
                    if !counts.contains_key(&Rc::as_ptr(inner)) {
                        stack.push((Rc::clone(inner), false));
                    }
                }
            }
            continue;
        }
        let total = node.children.iter().fold(0usize, |sum, child| {
            sum.saturating_add(match child {
                Built::Token(token) => usize::from(is_synthetic(token)),
                Built::Node(inner) => counts.get(&Rc::as_ptr(inner)).copied().unwrap_or(0),
            })
        });
        counts.insert(key, total);
    }
    counts.get(&Rc::as_ptr(root)).copied().unwrap_or(0)
}

// ===========================================================================
// Nested-generic-closer token splitting
// ===========================================================================

/// Split a merged multi-`>` token (`>>`/`>>>`) into one consumed `>` plus a
/// shorter remainder token, when the grammar is specifically trying to
/// match a bare `GREATER_THAN` — the classic C-family "nested generic
/// argument list" ambiguity (`Map<String, List<Integer>>`,
/// `Box<Box<Box<T>>>`): a context-free lexer cannot know it should *not*
/// merge consecutive `>` characters into a single right-shift-shaped token
/// without knowing it's inside a type-argument list, so it always merges
/// them (the same way a real `x >> 2` right-shift expression tokenizes) —
/// and the *parser*, which does have that context (it only ever asks for a
/// lone `GREATER_THAN` when closing exactly one generic-argument-list
/// level), is the only place this can be resolved.
///
/// Real parsers for C-family languages solve this exact problem with
/// contextual token-splitting rather than a lexer-level special case
/// (which would incorrectly break genuine `>>`/`>>>` shift operators
/// elsewhere in the same grammar). This is the same technique, applied at
/// the one call site (`match_token_reference`) where the grammar's
/// expectation (`expected_type`) and the token's actual shape can both be
/// seen at once.
///
/// Deliberately narrow: only fires for the exact
/// (`expected_type == "GREATER_THAN"`, `actual_type_name` is
/// `"RIGHT_SHIFT"` or `"UNSIGNED_RIGHT_SHIFT"`) pairing — the C-family
/// token-naming convention shared by this repo's Java and C# grammars
/// (confirmed identical in both `.tokens` files). A grammar using
/// different token names for these operators (or not defining them at
/// all) never reaches this function with a matching `actual_type_name`,
/// so this is a no-op for every other language this shared engine serves
/// — it cannot, by construction, affect Ruby/Python/Twig/etc. parsing.
///
/// Deliberately does NOT handle `GREATER_EQUALS`/`RIGHT_SHIFT_EQUALS`/
/// `UNSIGNED_RIGHT_SHIFT_EQUALS` (any `>`-run with a trailing `=`) —
/// those aren't pure `>` runs, so splitting a leading `>` off `>=` would
/// produce a nonsensical remainder (`=`, not a valid start of any further
/// token); `>=` immediately following a type-argument list is not valid
/// Java/C# syntax regardless (an assignment-shaped token can't follow a
/// generic close in an expression position), so no real program needs
/// this case handled.
///
/// Returns `(consumed, remainder)`: `consumed` is the single `>` token to
/// report as this match's result; `remainder` is written back into the
/// parser's own token stream at the *same* position (see the call site),
/// so the very next match attempt sees it fresh — this is what lets
/// `Map<String, List<Integer>>` close both nesting levels from one merged
/// `>>` token, one `GREATER_THAN` match at a time.
fn split_angle_bracket_run(token: &Token, expected_type: &str) -> Option<(Token, Token)> {
    if expected_type != "GREATER_THAN" {
        return None;
    }
    let actual_type_name = token.type_name.as_deref()?;
    let remainder_type_name = match actual_type_name {
        "RIGHT_SHIFT" => "GREATER_THAN",
        "UNSIGNED_RIGHT_SHIFT" => "RIGHT_SHIFT",
        _ => return None,
    };
    // Defensive: only split a token whose value is genuinely a bare run of
    // `>` characters matching the token name's own expected length — a
    // malformed/unexpected token shape (should never happen given how the
    // lexer emits these, but this function must not panic on it) falls
    // through to the normal "no match" path instead of guessing.
    if !token.value.chars().all(|c| c == '>') || token.value.len() < 2 {
        return None;
    }
    // Both halves originate from the same source bytes as `token`, so they
    // carry its `cv` id forward unchanged. `consumed` keeps `token`'s own
    // flags (it starts at the same position `token` did); `remainder`
    // starts mid-token with no newline in between, so it gets a clean
    // `None` — these are operator tokens, so neither
    // `TOKEN_PRECEDED_BY_NEWLINE` nor `TOKEN_CONTEXT_KEYWORD` is meaningful
    // for it regardless.
    let consumed = Token {
        type_: TokenType::Name,
        value: ">".to_string(),
        line: token.line,
        column: token.column,
        type_name: Some("GREATER_THAN".to_string()),
        flags: token.flags,
        cv: token.cv.clone(),
    };
    let remainder = Token {
        type_: TokenType::Name,
        value: token.value[1..].to_string(),
        line: token.line,
        column: token.column + 1,
        type_name: Some(remainder_type_name.to_string()),
        flags: None,
        cv: token.cv.clone(),
    };
    Some((consumed, remainder))
}

// ===========================================================================
// AST position computation
// ===========================================================================

/// The number of nodes and tokens [`to_grammar_node`] would create for
/// `root`: every appearance of a shared node counts again, as it would be
/// copied again.
///
/// It is computed without copying and without recursion. Each *distinct*
/// node's expanded size is worked out once (post-order over an explicit
/// stack, memoized by address), so the walk is linear in the DAG even when
/// the expansion is exponential. Sizes saturate, and the walk stops as soon
/// as any node's size passes `limit`: the caller only needs to know the tree
/// is too big, not by how much.
///
/// | child kind        | contributes                              |
/// |-------------------|------------------------------------------|
/// | `Built::Token`    | 1                                        |
/// | `Built::Node(n)`  | the expanded size of `n`, every time     |
/// | the node itself   | 1                                        |
fn expanded_tree_size(root: &Rc<BuiltNode>, limit: usize) -> usize {
    let mut sizes: HashMap<*const BuiltNode, usize> = HashMap::new();
    // (node, children already pushed?)
    let mut stack: Vec<(&BuiltNode, bool)> = vec![(root.as_ref(), false)];
    while let Some((node, expanded)) = stack.pop() {
        let key = node as *const BuiltNode;
        if sizes.contains_key(&key) {
            continue;
        }
        if !expanded {
            stack.push((node, true));
            for child in &node.children {
                if let Built::Node(inner) = child {
                    if !sizes.contains_key(&(inner.as_ref() as *const BuiltNode)) {
                        stack.push((inner.as_ref(), false));
                    }
                }
            }
            continue;
        }
        let mut size: usize = 1;
        for child in &node.children {
            let add = match child {
                Built::Token(_) => 1,
                Built::Node(inner) => sizes[&(inner.as_ref() as *const BuiltNode)],
            };
            size = size.saturating_add(add);
        }
        if size > limit {
            return size;
        }
        sizes.insert(key, size);
    }
    sizes[&(root.as_ref() as *const BuiltNode)]
}

/// Convert a finished [`BuiltNode`] tree into the public, owned
/// [`GrammarASTNode`] form. Runs once per parse, after the memo has done its
/// work, so each node is copied exactly once.
///
/// Positions are computed bottom-up on the way: a node starts where its
/// first child that holds a token starts, and ends where its last one ends.
/// Children are converted first, so each child already knows its own span,
/// and no subtree is walked twice.
fn to_grammar_node(node: &BuiltNode) -> GrammarASTNode {
    let children: Vec<ASTNodeOrToken> = node
        .children
        .iter()
        .map(|child| match child {
            Built::Node(inner) => ASTNodeOrToken::Node(to_grammar_node(inner)),
            Built::Token(token) => ASTNodeOrToken::Token(token.clone()),
        })
        .collect();
    // A synthetic (`@asi`) token stands at the *next* token's position, so
    // it would stretch a statement's span into the following statement; it
    // is skipped, and a node holding only synthetic tokens has no span.
    let start = children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(token) if is_synthetic(token) => None,
        ASTNodeOrToken::Token(token) => Some((token.line, token.column)),
        ASTNodeOrToken::Node(inner) => inner.start_line.zip(inner.start_column),
    });
    let end = children.iter().rev().find_map(|child| match child {
        ASTNodeOrToken::Token(token) if is_synthetic(token) => None,
        ASTNodeOrToken::Token(token) => Some((token.line, token.column)),
        ASTNodeOrToken::Node(inner) => inner.end_line.zip(inner.end_column),
    });
    GrammarASTNode {
        rule_name: node.rule_name.to_string(),
        children,
        start_line: start.map(|(line, _)| line),
        start_column: start.map(|(_, column)| column),
        end_line: end.map(|(line, _)| line),
        end_column: end.map(|(_, column)| column),
    }
}

// ===========================================================================
// AST walking utilities
// ===========================================================================

/// Visitor interface for [`walk_ast`].
///
/// Both callbacks are optional. Each receives the current node and its parent
/// (or `None` for the root). Returning `Some(node)` replaces the visited node;
/// returning `None` keeps the original.
pub trait ASTVisitor {
    /// Called before visiting children. Return `Some` to replace the node.
    fn enter(&mut self, _node: &GrammarASTNode, _parent: Option<&GrammarASTNode>) -> Option<GrammarASTNode> {
        None
    }
    /// Called after visiting children. Return `Some` to replace the node.
    fn leave(&mut self, _node: &GrammarASTNode, _parent: Option<&GrammarASTNode>) -> Option<GrammarASTNode> {
        None
    }
}

/// Depth-first walk of an AST tree with enter/leave visitor callbacks.
///
/// Visitor callbacks can return a replacement node or `None` (keep original).
/// Token children are not visited -- only `GrammarASTNode` children are walked.
///
/// This is the generic traversal primitive. Language packages use it for
/// cover grammar rewriting, desugaring, and semantic analysis.
pub fn walk_ast(node: &GrammarASTNode, visitor: &mut dyn ASTVisitor) -> GrammarASTNode {
    // Iterative on purpose: `node` may be a caller-built tree of any depth
    // (see the note on `GrammarASTNode`), and a recursive walk would spend a
    // native stack frame per level. The explicit `stack` below holds one
    // `Frame` per node currently being walked, i.e. the path from the root.
    //
    // The recursive version cloned the whole subtree at every node it
    // entered, which is quadratic on a deep tree. Here a node the visitor
    // does not replace is walked in place (`Cur::Orig`, a borrow of the
    // input) and only the walked result is built.

    /// The node a frame is walking: borrowed from the input, or owned (a
    /// visitor replacement, or a copy of a child of one).
    enum Cur<'a> {
        Orig(&'a GrammarASTNode),
        Owned(GrammarASTNode),
    }
    impl Cur<'_> {
        fn get(&self) -> &GrammarASTNode {
            match self {
                Cur::Orig(n) => n,
                Cur::Owned(n) => n,
            }
        }
    }
    struct Frame<'a> {
        cur: Cur<'a>,
        /// Index of the next child of `cur` to visit.
        next: usize,
        /// Walked children so far, in order.
        walked: Vec<ASTNodeOrToken>,
    }

    /// Run `enter` on `src`; a replacement wins, otherwise keep `src`.
    fn enter<'a>(
        src: Cur<'a>,
        parent: Option<&GrammarASTNode>,
        visitor: &mut dyn ASTVisitor,
    ) -> Frame<'a> {
        let replacement = visitor.enter(src.get(), parent);
        let cur = match replacement {
            Some(r) => Cur::Owned(r),
            None => src,
        };
        Frame { cur, next: 0, walked: Vec::new() }
    }

    let mut stack: Vec<Frame> = vec![enter(Cur::Orig(node), None, visitor)];
    loop {
        let top = stack.last_mut().expect("stack is non-empty inside the loop");
        let len = top.cur.get().children.len();
        if top.next < len {
            let i = top.next;
            top.next += 1;
            // Decide what to do with child `i` while borrowing `top`; the
            // borrow ends before anything is pushed.
            let child_cur: Option<Cur> = match &top.cur {
                Cur::Orig(parent) => match &parent.children[i] {
                    ASTNodeOrToken::Token(t) => {
                        top.walked.push(ASTNodeOrToken::Token(t.clone()));
                        None
                    }
                    // `parent` is `&'a GrammarASTNode`, so the child borrow
                    // outlives this frame.
                    ASTNodeOrToken::Node(child) => Some(Cur::Orig(child)),
                },
                Cur::Owned(parent) => match &parent.children[i] {
                    ASTNodeOrToken::Token(t) => {
                        top.walked.push(ASTNodeOrToken::Token(t.clone()));
                        None
                    }
                    // The parent is owned by this frame, which is about to
                    // sit under a new one on the stack: copy the child out.
                    ASTNodeOrToken::Node(child) => {
                        Some(Cur::Owned(clone_node_iterative(child)))
                    }
                },
            };
            if let Some(child_cur) = child_cur {
                // Re-borrow `top` immutably for the parent argument only.
                let frame = {
                    let parent = stack.last().expect("non-empty").cur.get();
                    enter(child_cur, Some(parent), visitor)
                };
                stack.push(frame);
            }
            continue;
        }

        // All children visited: assemble the walked node and run `leave`.
        let frame = stack.pop().expect("non-empty");
        let mut current = match frame.cur {
            Cur::Orig(n) => GrammarASTNode {
                rule_name: n.rule_name.clone(),
                children: Vec::new(),
                start_line: n.start_line,
                start_column: n.start_column,
                end_line: n.end_line,
                end_column: n.end_column,
            },
            Cur::Owned(mut n) => {
                n.children = Vec::new();
                n
            }
        };
        current.children = frame.walked;
        let parent = stack.last().map(|f| f.cur.get());
        let result = match visitor.leave(&current, parent) {
            Some(replacement) => replacement,
            None => current,
        };
        match stack.last_mut() {
            Some(up) => up.walked.push(ASTNodeOrToken::Node(result)),
            None => return result,
        }
    }
}

/// Find all nodes matching a rule name (depth-first, pre-order).
///
/// Iterative (an explicit `Vec`-backed stack), not recursive, deliberately:
/// this is a public entry point that accepts any caller-constructed
/// `GrammarASTNode`, not only trees produced by [`GrammarParser::parse`]'s
/// own depth-capped recursion. `/security-review` flagged the original
/// recursive version as a CWE-674 uncontrolled-recursion risk — a
/// pathologically deep hand-built tree handed straight to this function
/// could overflow the native call stack, an *uncatchable* crash no
/// `Result` could report. An iterative walk has no such ceiling: its
/// "stack" is heap-allocated and bounded by available memory, not the
/// thread's fixed native stack size, and it can't be bypassed by a caller
/// skipping `GrammarParser` entirely (as at least one `-to-semantic-ir`
/// frontend's own `compile()` does, working directly with a raw
/// `GrammarASTNode`). Preserves the original recursive version's
/// visitation order: a node is checked before its children, and each
/// child's own subtree is fully explored before moving to the next
/// sibling.
pub fn find_nodes(node: &GrammarASTNode, rule_name: &str) -> Vec<GrammarASTNode> {
    let mut results = Vec::new();
    let mut stack: Vec<&GrammarASTNode> = vec![node];
    while let Some(current) = stack.pop() {
        if current.rule_name == rule_name {
            // `clone_node_iterative`, not `current.clone()` -- see its own
            // doc comment. A plain `.clone()` here would use
            // `GrammarASTNode`'s derived `Clone`, which is itself a
            // recursive walk of the same nested structure this function
            // was rewritten to stop recursing over. Matching a rule near
            // the *root* of a deep hand-built tree (an ordinary usage
            // pattern -- e.g. searching for an ancestor/wrapper rule
            // rather than a deeply-buried leaf) would silently reopen the
            // exact native-stack-overflow this whole rewrite exists to
            // close, just moved from the traversal into the clone.
            // Caught by `/security-review`.
            results.push(clone_node_iterative(current));
        }
        // Push in reverse so the leftmost child ends up on top of the
        // stack and is therefore popped (and thus visited) first --
        // reproducing the same left-to-right pre-order traversal the
        // original recursive version walked.
        for child in current.children.iter().rev() {
            if let ASTNodeOrToken::Node(child_node) = child {
                stack.push(child_node);
            }
        }
    }
    results
}

/// Deep-clone a `GrammarASTNode` without native recursion.
///
/// `GrammarASTNode`'s derived `Clone` walks `children: Vec<ASTNodeOrToken>`
/// the same way its `Drop` glue does — recursively, one native call frame
/// per nesting level. Plain `node.clone()` on a pathologically deep,
/// caller-constructed tree is exactly as CWE-674-vulnerable as the
/// recursive traversal [`find_nodes`] was rewritten to stop using, and
/// reaching it is not exotic: it fires on any match near the root of a
/// deep tree. This performs the equivalent deep clone iteratively —
/// post-order, using an explicit heap-allocated stack of "still assembling
/// this node's cloned children" frames instead of the native call stack,
/// so depth is bounded only by available memory.
fn clone_node_iterative(node: &GrammarASTNode) -> GrammarASTNode {
    struct Frame<'a> {
        source: &'a GrammarASTNode,
        remaining: std::slice::Iter<'a, ASTNodeOrToken>,
        cloned_children: Vec<ASTNodeOrToken>,
    }

    fn finish(frame: Frame) -> GrammarASTNode {
        GrammarASTNode {
            rule_name: frame.source.rule_name.clone(),
            children: frame.cloned_children,
            start_line: frame.source.start_line,
            start_column: frame.source.start_column,
            end_line: frame.source.end_line,
            end_column: frame.source.end_column,
        }
    }

    let mut stack = vec![Frame {
        source: node,
        remaining: node.children.iter(),
        cloned_children: Vec::new(),
    }];

    loop {
        let top = stack.last_mut().expect("stack is never empty inside this loop");
        match top.remaining.next() {
            // A token is a flat struct with no nested GrammarASTNode --
            // its own derived Clone is already O(1), no rewrite needed.
            Some(ASTNodeOrToken::Token(tok)) => {
                top.cloned_children.push(ASTNodeOrToken::Token(tok.clone()));
            }
            Some(ASTNodeOrToken::Node(child)) => {
                stack.push(Frame {
                    source: child,
                    remaining: child.children.iter(),
                    cloned_children: Vec::new(),
                });
            }
            None => {
                let frame = stack.pop().expect("just matched via stack.last_mut()");
                let cloned = finish(frame);
                match stack.last_mut() {
                    Some(parent) => parent.cloned_children.push(ASTNodeOrToken::Node(cloned)),
                    None => return cloned,
                }
            }
        }
    }
}

/// Collect all tokens in depth-first order, optionally filtered by type.
///
/// If `type_filter` is `None`, all tokens are collected. If `Some(type_name)`,
/// only tokens whose effective type name matches are collected.
///
/// Iterative for the same reason [`find_nodes`] is — see its doc comment.
/// Uses an explicit stack of child-slice iterators (rather than a stack of
/// nodes, as `find_nodes` uses) because token results must interleave
/// correctly with descending into sibling nodes: a `children` list mixes
/// `Token` and `Node` entries in source order, so each node's children
/// need to resume exactly where they left off after a nested node's own
/// subtree has been fully drained, not be visited as one atomic unit.
pub fn collect_tokens(node: &GrammarASTNode, type_filter: Option<&str>) -> Vec<Token> {
    let mut results = Vec::new();
    let mut stack: Vec<std::slice::Iter<'_, ASTNodeOrToken>> = vec![node.children.iter()];
    while let Some(top) = stack.last_mut() {
        match top.next() {
            None => {
                stack.pop();
            }
            Some(ASTNodeOrToken::Node(child_node)) => {
                stack.push(child_node.children.iter());
            }
            Some(ASTNodeOrToken::Token(tok)) => {
                match type_filter {
                    None => results.push(tok.clone()),
                    Some(type_name) => {
                        if tok.effective_type_name() == type_name {
                            results.push(tok.clone());
                        }
                    }
                }
            }
        }
    }
    results
}

// ===========================================================================
// Newline detection — scan grammar for NEWLINE references
// ===========================================================================

// ===========================================================================
// FIRST sets (used only at the depth cap)
// ===========================================================================

/// One rule's (or element's) FIRST information during the fixpoint.
#[derive(Clone, PartialEq)]
enum First {
    /// `leaves` are `Literal` / `TokenReference` elements; `nullable` means
    /// the element can match the empty string.
    Known { leaves: Vec<GrammarElement>, nullable: bool },
    /// Cannot be summarised (lookahead, predicate, auto-insert, unknown
    /// rule). Absorbing: the depth cap always refuses such a rule.
    Unknown,
}

fn merge_leaves(into: &mut Vec<GrammarElement>, from: Vec<GrammarElement>) {
    for leaf in from {
        if !into.contains(&leaf) {
            into.push(leaf);
        }
    }
}

/// Equality of two FIRST results as SETS (leaf order is irrelevant), so the
/// fixpoint cannot chase a mere permutation forever.
fn same_first(a: &First, b: &First) -> bool {
    match (a, b) {
        (
            First::Known { leaves: la, nullable: na },
            First::Known { leaves: lb, nullable: nb },
        ) => {
            na == nb
                && la.len() == lb.len()
                && la.iter().all(|x| lb.contains(x))
        }
        (First::Unknown, First::Unknown) => true,
        _ => false,
    }
}

fn first_of_element(
    element: &GrammarElement,
    rule_ids: &HashMap<&str, usize>,
    current: &[First],
) -> First {
    let token = |name: &String| First::Known {
        leaves: vec![GrammarElement::TokenReference { name: name.clone() }],
        nullable: false,
    };
    match element {
        GrammarElement::Literal { .. } => First::Known {
            leaves: vec![element.clone()],
            nullable: false,
        },
        GrammarElement::TokenReference { name } => token(name),
        GrammarElement::RuleReference { name } => {
            if name.chars().all(|c| c.is_uppercase() || c == '_') {
                token(name)
            } else {
                match rule_ids.get(name.as_str()) {
                    Some(&i) => current[i].clone(),
                    None => First::Unknown,
                }
            }
        }
        GrammarElement::Sequence { elements } => {
            let mut leaves = Vec::new();
            for sub in elements {
                match first_of_element(sub, rule_ids, current) {
                    First::Unknown => return First::Unknown,
                    First::Known { leaves: l, nullable } => {
                        merge_leaves(&mut leaves, l);
                        if !nullable {
                            return First::Known { leaves, nullable: false };
                        }
                    }
                }
            }
            // Every element nullable (or the sequence is empty).
            First::Known { leaves, nullable: true }
        }
        GrammarElement::Alternation { choices } => {
            let mut leaves = Vec::new();
            let mut any_nullable = false;
            for c in choices {
                match first_of_element(c, rule_ids, current) {
                    First::Unknown => return First::Unknown,
                    First::Known { leaves: l, nullable } => {
                        merge_leaves(&mut leaves, l);
                        any_nullable |= nullable;
                    }
                }
            }
            First::Known { leaves, nullable: any_nullable }
        }
        GrammarElement::Repetition { element: inner }
        | GrammarElement::Optional { element: inner } => {
            match first_of_element(inner, rule_ids, current) {
                First::Known { leaves, .. } => First::Known { leaves, nullable: true },
                First::Unknown => First::Unknown,
            }
        }
        GrammarElement::Group { element: inner } | GrammarElement::OneOrMore { element: inner } => {
            first_of_element(inner, rule_ids, current)
        }
        GrammarElement::SeparatedRepetition { element: inner, separator, at_least_one } => {
            match first_of_element(inner, rule_ids, current) {
                First::Known { mut leaves, nullable } => {
                    // `{ [ "n" ] // "," }+` can START with the separator: the
                    // first element matches empty and the separator comes
                    // next. So a nullable element contributes FIRST(sep) too.
                    if nullable {
                        match first_of_element(separator, rule_ids, current) {
                            First::Known { leaves: sep_leaves, .. } => {
                                merge_leaves(&mut leaves, sep_leaves);
                            }
                            First::Unknown => return First::Unknown,
                        }
                    }
                    First::Known { leaves, nullable: nullable || !*at_least_one }
                }
                First::Unknown => First::Unknown,
            }
        }
        // Zero-width or context-reading elements: be conservative.
        GrammarElement::PositiveLookahead { .. }
        | GrammarElement::NegativeLookahead { .. }
        | GrammarElement::AdjacencyPredicate { .. }
        | GrammarElement::AutoInsert { .. } => First::Unknown,
    }
}

/// Collect the rules an element can reference at its FIRST position (before
/// any input has been consumed): the same walk as `first_of_element`, but
/// recording rule indices instead of tokens. Zero-width elements (lookahead)
/// are walked too and treated as nullable, which only over-approximates.
fn prefix_refs(
    element: &GrammarElement,
    rule_ids: &HashMap<&str, usize>,
    current: &[First],
    out: &mut Vec<usize>,
) {
    let nullable = |el: &GrammarElement| match first_of_element(el, rule_ids, current) {
        First::Known { nullable, .. } => nullable,
        First::Unknown => true,
    };
    match element {
        GrammarElement::RuleReference { name } => {
            if !name.chars().all(|c| c.is_uppercase() || c == '_') {
                if let Some(&i) = rule_ids.get(name.as_str()) {
                    out.push(i);
                }
            }
        }
        GrammarElement::Sequence { elements } => {
            for sub in elements {
                prefix_refs(sub, rule_ids, current, out);
                if !nullable(sub) {
                    break;
                }
            }
        }
        GrammarElement::Alternation { choices } => {
            for c in choices {
                prefix_refs(c, rule_ids, current, out);
            }
        }
        GrammarElement::Repetition { element: inner }
        | GrammarElement::Optional { element: inner }
        | GrammarElement::Group { element: inner }
        | GrammarElement::OneOrMore { element: inner }
        | GrammarElement::PositiveLookahead { element: inner }
        | GrammarElement::NegativeLookahead { element: inner } => {
            prefix_refs(inner, rule_ids, current, out);
        }
        GrammarElement::SeparatedRepetition { element: inner, separator, .. } => {
            prefix_refs(inner, rule_ids, current, out);
            if nullable(inner) {
                prefix_refs(separator, rule_ids, current, out);
            }
        }
        GrammarElement::Literal { .. }
        | GrammarElement::TokenReference { .. }
        | GrammarElement::AdjacencyPredicate { .. }
        | GrammarElement::AutoInsert { .. } => {}
    }
}

/// Compute `rule index -> Some(leaves)` for every rule that is provably
/// non-nullable with a known FIRST set, `None` otherwise. A monotone
/// fixpoint (leaf sets only grow, nullable only goes false -> true, and
/// Unknown is absorbing) over the rules, so left and mutual recursion are
/// handled. The result is always a SUPERSET of the tokens that can start a
/// match, which is the safe direction (see `provable_answer_at_cap`).
///
/// PREFIX CYCLES. Skipping a rule's evaluation is only invisible if that
/// evaluation could not have written anything the rest of the parse reads.
/// The one place evaluation depends on context is the left-recursion cut:
/// when an ancestor is `in_progress` at the same position, a sub-rule that
/// reaches it memoises a context-dependent `None`. A rule can reach an
/// in-progress ancestor at the same position only through a cycle of
/// first-position ("prefix") references. So every rule that is ON a prefix
/// cycle, or whose prefix-reference closure REACHES one, gets no FIRST set
/// (always refused, exactly as before). This is the precise version (not "no
/// skipping anywhere if the grammar has a cycle"): rules that cannot reach a
/// prefix cycle keep their FIRST sets.
fn compute_first_sets(grammar: &ParserGrammar) -> Vec<Option<Rc<[GrammarElement]>>> {
    let rule_ids: HashMap<&str, usize> = grammar
        .rules
        .iter()
        .enumerate()
        .map(|(i, r)| (r.name.as_str(), i))
        .collect();
    let mut current: Vec<First> = grammar
        .rules
        .iter()
        .map(|_| First::Known { leaves: Vec::new(), nullable: false })
        .collect();
    loop {
        let mut changed = false;
        for (i, rule) in grammar.rules.iter().enumerate() {
            let next = first_of_element(&rule.body, &rule_ids, &current);
            if !same_first(&next, &current[i]) {
                current[i] = next;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // Prefix-reference graph and, per rule, everything reachable in >= 1 step.
    let n = grammar.rules.len();
    let edges: Vec<Vec<usize>> = grammar
        .rules
        .iter()
        .map(|rule| {
            let mut out = Vec::new();
            prefix_refs(&rule.body, &rule_ids, &current, &mut out);
            out.sort_unstable();
            out.dedup();
            out
        })
        .collect();
    let mut reach: Vec<Vec<bool>> = Vec::with_capacity(n);
    for start in 0..n {
        let mut seen = vec![false; n];
        let mut stack: Vec<usize> = edges[start].clone();
        while let Some(node) = stack.pop() {
            if !seen[node] {
                seen[node] = true;
                stack.extend(edges[node].iter().copied());
            }
        }
        reach.push(seen);
    }
    let on_cycle: Vec<bool> = (0..n).map(|i| reach[i][i]).collect();

    current
        .into_iter()
        .enumerate()
        .map(|(i, f)| {
            let reaches_cycle = on_cycle[i] || (0..n).any(|j| reach[i][j] && on_cycle[j]);
            match f {
                First::Known { leaves, nullable: false } if !reaches_cycle => {
                    Some(Rc::from(leaves))
                }
                _ => None,
            }
        })
        .collect()
}

/// Check if any rule in the grammar references the NEWLINE token.
fn grammar_references_newline(grammar: &ParserGrammar) -> bool {
    grammar.rules.iter().any(|rule| element_references_newline(&rule.body))
}

/// Whether any rule of the grammar contains an `@asi` element.
fn grammar_uses_auto_insert(grammar: &ParserGrammar) -> bool {
    grammar.rules.iter().any(|rule| element_uses_auto_insert(&rule.body))
}

/// Recursively check if a grammar element is, or contains, `@asi`.
fn element_uses_auto_insert(element: &GrammarElement) -> bool {
    match element {
        GrammarElement::AutoInsert { .. } => true,
        GrammarElement::Sequence { elements } => elements.iter().any(element_uses_auto_insert),
        GrammarElement::Alternation { choices } => choices.iter().any(element_uses_auto_insert),
        GrammarElement::Repetition { element: inner }
        | GrammarElement::Optional { element: inner }
        | GrammarElement::Group { element: inner }
        | GrammarElement::PositiveLookahead { element: inner }
        | GrammarElement::NegativeLookahead { element: inner }
        | GrammarElement::OneOrMore { element: inner } => element_uses_auto_insert(inner),
        GrammarElement::SeparatedRepetition { element, separator, .. } => {
            element_uses_auto_insert(element) || element_uses_auto_insert(separator)
        }
        GrammarElement::TokenReference { .. }
        | GrammarElement::RuleReference { .. }
        | GrammarElement::Literal { .. }
        | GrammarElement::AdjacencyPredicate { .. } => false,
    }
}

/// Recursively check if a grammar element references NEWLINE.
fn element_references_newline(element: &GrammarElement) -> bool {
    match element {
        GrammarElement::TokenReference { name } => name == "NEWLINE",
        GrammarElement::RuleReference { name } => name == "NEWLINE",
        GrammarElement::Sequence { elements } => {
            elements.iter().any(element_references_newline)
        }
        GrammarElement::Alternation { choices } => {
            choices.iter().any(element_references_newline)
        }
        GrammarElement::Repetition { element: inner }
        | GrammarElement::Optional { element: inner }
        | GrammarElement::Group { element: inner }
        | GrammarElement::PositiveLookahead { element: inner }
        | GrammarElement::NegativeLookahead { element: inner }
        | GrammarElement::OneOrMore { element: inner } => {
            element_references_newline(inner)
        }
        GrammarElement::SeparatedRepetition { element, separator, .. } => {
            element_references_newline(element) || element_references_newline(separator)
        }
        // `@newline_before` and friends read token flags; they do not make
        // newlines significant (that is their whole point).
        // `@asi` cannot insert a NEWLINE, and a NEWLINE closer is already
        // covered by its line-break condition, so it never needs newlines
        // as tokens either.
        GrammarElement::Literal { .. }
        | GrammarElement::AdjacencyPredicate { .. }
        | GrammarElement::AutoInsert { .. } => false,
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use grammar_tools::parser_grammar::{GrammarElement, GrammarRule, ParserGrammar};

    /// Helper: create a token with default position.
    fn tok(type_: TokenType, value: &str) -> Token {
        Token { cv: None,
            type_,
            value: value.to_string(),
            line: 1,
            column: 1,
            type_name: None, flags: None,
        }
    }

    /// Helper: create a token with a string type name.
    fn tok_named(type_: TokenType, value: &str, type_name: &str) -> Token {
        Token { cv: None,
            type_,
            value: value.to_string(),
            line: 1,
            column: 1,
            type_name: Some(type_name.to_string()),
            flags: None,
        }
    }

    /// Build a simple test grammar:
    ///
    /// ```text
    /// expression = term { PLUS term } ;
    /// term       = NUMBER ;
    /// ```
    fn simple_grammar() -> ParserGrammar {
        ParserGrammar {
            rules: vec![
                GrammarRule {
                    name: "expression".to_string(),
                    body: GrammarElement::Sequence {
                        elements: vec![
                            GrammarElement::RuleReference { name: "term".to_string() },
                            GrammarElement::Repetition {
                                element: Box::new(GrammarElement::Sequence {
                                    elements: vec![
                                        GrammarElement::TokenReference { name: "PLUS".to_string() },
                                        GrammarElement::RuleReference { name: "term".to_string() },
                                    ],
                                }),
                            },
                        ],
                    },
                    line_number: 1,
                },
                GrammarRule {
                    name: "term".to_string(),
                    body: GrammarElement::TokenReference { name: "NUMBER".to_string() },
                    line_number: 2,
                },
            ],
            version: 0,
        }
    }

    // -----------------------------------------------------------------------
    // Basic parsing
    // -----------------------------------------------------------------------

    #[test]
    fn test_grammar_parse_single_number() {
        let tokens = vec![
            tok(TokenType::Number, "42"),
            tok(TokenType::Eof, ""),
        ];
        let grammar = simple_grammar();
        let mut parser = GrammarParser::new(tokens, grammar);
        let result = parser.parse().unwrap();
        assert_eq!(result.rule_name, "expression");
        assert_eq!(result.children.len(), 1);
    }

    #[test]
    fn test_grammar_parse_addition() {
        let tokens = vec![
            tok(TokenType::Number, "1"),
            tok(TokenType::Plus, "+"),
            tok(TokenType::Number, "2"),
            tok(TokenType::Eof, ""),
        ];
        let grammar = simple_grammar();
        let mut parser = GrammarParser::new(tokens, grammar);
        let result = parser.parse().unwrap();
        assert_eq!(result.rule_name, "expression");
        assert_eq!(result.children.len(), 3);
    }

    #[test]
    fn test_grammar_parse_chained_addition() {
        let tokens = vec![
            tok(TokenType::Number, "1"),
            tok(TokenType::Plus, "+"),
            tok(TokenType::Number, "2"),
            tok(TokenType::Plus, "+"),
            tok(TokenType::Number, "3"),
            tok(TokenType::Eof, ""),
        ];
        let grammar = simple_grammar();
        let mut parser = GrammarParser::new(tokens, grammar);
        let result = parser.parse().unwrap();
        assert_eq!(result.children.len(), 5);
    }

    #[test]
    fn test_grammar_parse_empty_grammar() {
        let tokens = vec![tok(TokenType::Eof, "")];
        let grammar = ParserGrammar { rules: vec![], version: 0 };
        let mut parser = GrammarParser::new(tokens, grammar);
        assert!(parser.parse().is_err());
    }

    // -----------------------------------------------------------------------
    // Alternation, Optional, Literal, Group
    // -----------------------------------------------------------------------

    #[test]
    fn test_grammar_parse_alternation() {
        let grammar = ParserGrammar {
            rules: vec![GrammarRule {
                name: "value".to_string(),
                body: GrammarElement::Alternation {
                    choices: vec![
                        GrammarElement::TokenReference { name: "NUMBER".to_string() },
                        GrammarElement::TokenReference { name: "NAME".to_string() },
                    ],
                },
                line_number: 1,
            }],
            version: 0,
        };

        let tokens = vec![tok(TokenType::Number, "42"), tok(TokenType::Eof, "")];
        let mut parser = GrammarParser::new(tokens, grammar.clone());
        assert!(parser.parse().is_ok());

        let tokens = vec![tok(TokenType::Name, "x"), tok(TokenType::Eof, "")];
        let mut parser = GrammarParser::new(tokens, grammar);
        assert!(parser.parse().is_ok());
    }

    #[test]
    fn test_grammar_parse_optional() {
        let grammar = ParserGrammar {
            rules: vec![GrammarRule {
                name: "maybe_number".to_string(),
                body: GrammarElement::Optional {
                    element: Box::new(GrammarElement::TokenReference {
                        name: "NUMBER".to_string(),
                    }),
                },
                line_number: 1,
            }],
            version: 0,
        };

        let tokens = vec![tok(TokenType::Number, "42"), tok(TokenType::Eof, "")];
        let mut parser = GrammarParser::new(tokens, grammar.clone());
        let result = parser.parse().unwrap();
        assert_eq!(result.children.len(), 1);

        let tokens = vec![tok(TokenType::Eof, "")];
        let mut parser = GrammarParser::new(tokens, grammar);
        let result = parser.parse().unwrap();
        assert_eq!(result.children.len(), 0);
    }

    #[test]
    fn test_grammar_parse_literal() {
        let grammar = ParserGrammar {
            rules: vec![GrammarRule {
                name: "greeting".to_string(),
                body: GrammarElement::Literal {
                    value: "hello".to_string(),
                },
                line_number: 1,
            }],
            version: 0,
        };
        let tokens = vec![tok(TokenType::Name, "hello"), tok(TokenType::Eof, "")];
        let mut parser = GrammarParser::new(tokens, grammar);
        let result = parser.parse().unwrap();
        assert_eq!(result.rule_name, "greeting");
    }

    /// Bug fix: a `Literal` element matches an operator/keyword LEXEME by
    /// its spelling -- the "dispatches by value" trick every grammar
    /// comment describes for tokens the lexer leaves on a catch-all type
    /// (`<`, `<<`, `&&`, `and`, …). But `TokenType::String` carries
    /// arbitrary user-supplied string-LITERAL CONTENT, not a lexeme.
    /// Before this fix, `Literal { value: "hello" }` matched a `String`
    /// token whose CONTENT happened to be `"hello"` just as readily as a
    /// `Name`-typed operator token spelled `hello` -- e.g. Ruby's
    /// `foo(1, "*")` had its `"*"` STRING ARGUMENT silently swallowed by
    /// `call_arg`'s `[ "*" | "**" | "&" ] expression` splat-marker
    /// alternative, leaving the actual `expression` with nothing to
    /// consume and producing a confusing parse failure for an ordinary
    /// Ruby program.
    #[test]
    fn test_literal_does_not_match_a_string_token_with_the_same_content() {
        let grammar = ParserGrammar {
            rules: vec![GrammarRule {
                name: "greeting".to_string(),
                body: GrammarElement::Literal {
                    value: "hello".to_string(),
                },
                line_number: 1,
            }],
            version: 0,
        };
        // A STRING token whose CONTENT is "hello" (e.g. Ruby source
        // `"hello"`) must NOT satisfy a `Literal { value: "hello" }`
        // element -- only a non-String token spelled `hello` (the
        // catch-all-Name-typed operator/keyword case this element exists
        // for) should.
        let tokens = vec![tok(TokenType::String, "hello"), tok(TokenType::Eof, "")];
        let mut parser = GrammarParser::new(tokens, grammar);
        assert!(
            parser.parse().is_err(),
            "a String-typed token must not satisfy a Literal match on its content"
        );
    }

    #[test]
    fn test_grammar_parse_group() {
        let grammar = ParserGrammar {
            rules: vec![GrammarRule {
                name: "expr".to_string(),
                body: GrammarElement::Sequence {
                    elements: vec![
                        GrammarElement::TokenReference { name: "NUMBER".to_string() },
                        GrammarElement::Group {
                            element: Box::new(GrammarElement::Alternation {
                                choices: vec![
                                    GrammarElement::TokenReference { name: "PLUS".to_string() },
                                    GrammarElement::TokenReference { name: "MINUS".to_string() },
                                ],
                            }),
                        },
                        GrammarElement::TokenReference { name: "NUMBER".to_string() },
                    ],
                },
                line_number: 1,
            }],
            version: 0,
        };

        let tokens = vec![
            tok(TokenType::Number, "1"),
            tok(TokenType::Plus, "+"),
            tok(TokenType::Number, "2"),
            tok(TokenType::Eof, ""),
        ];
        let mut parser = GrammarParser::new(tokens, grammar);
        assert_eq!(parser.parse().unwrap().children.len(), 3);
    }

    // -----------------------------------------------------------------------
    // AST node helpers
    // -----------------------------------------------------------------------

    #[test]
    fn test_ast_node_helpers() {
        let leaf = GrammarASTNode {
            rule_name: "number".to_string(),
            children: vec![ASTNodeOrToken::Token(tok(TokenType::Number, "42"))],
            start_line: None, start_column: None, end_line: None, end_column: None,
        };
        assert!(leaf.is_leaf());
        assert_eq!(leaf.token().unwrap().value, "42");

        let non_leaf = GrammarASTNode {
            rule_name: "expr".to_string(),
            children: vec![
                ASTNodeOrToken::Node(leaf.clone()),
                ASTNodeOrToken::Token(tok(TokenType::Plus, "+")),
            ],
            start_line: None, start_column: None, end_line: None, end_column: None,
        };
        assert!(!non_leaf.is_leaf());
        assert!(non_leaf.token().is_none());
    }

    // -----------------------------------------------------------------------
    // find_nodes / collect_tokens (`/security-review` CWE-674 hardening)
    // -----------------------------------------------------------------------

    fn leaf_node(rule_name: &str, tok: Token) -> GrammarASTNode {
        GrammarASTNode {
            rule_name: rule_name.to_string(),
            children: vec![ASTNodeOrToken::Token(tok)],
            start_line: None, start_column: None, end_line: None, end_column: None,
        }
    }

    fn wrap_node(rule_name: &str, children: Vec<ASTNodeOrToken>) -> GrammarASTNode {
        GrammarASTNode {
            rule_name: rule_name.to_string(),
            children,
            start_line: None, start_column: None, end_line: None, end_column: None,
        }
    }

    /// `find_nodes` must visit the root before its children, and each
    /// child's own subtree before moving to the next sibling -- the same
    /// order the original recursive version walked.
    #[test]
    fn find_nodes_visits_in_pre_order_left_to_right() {
        let a = wrap_node("target", vec![ASTNodeOrToken::Token(tok(TokenType::Number, "1"))]);
        let b_inner = wrap_node("target", vec![ASTNodeOrToken::Token(tok(TokenType::Number, "2"))]);
        let b = wrap_node("wrapper", vec![ASTNodeOrToken::Node(b_inner)]);
        let root = wrap_node(
            "target",
            vec![ASTNodeOrToken::Node(a), ASTNodeOrToken::Node(b)],
        );

        let matches = find_nodes(&root, "target");
        assert_eq!(matches.len(), 3);
        // Root first (its own child is a Node, not a Token), then "a"
        // (left child, value "1"), then "b"'s nested "target" (value "2").
        let values: Vec<&str> = matches
            .iter()
            .map(|n| match &n.children[0] {
                ASTNodeOrToken::Token(t) => t.value.as_str(),
                ASTNodeOrToken::Node(_) => "<root>",
            })
            .collect();
        assert_eq!(values[1], "1");
        assert_eq!(values[2], "2");
    }

    /// `collect_tokens` must interleave correctly with node descent: a
    /// bare token sibling and a nested node's own tokens must come out in
    /// source order, not "all direct tokens then all nested tokens."
    #[test]
    fn collect_tokens_preserves_source_order_across_nested_nodes() {
        let inner = wrap_node(
            "inner",
            vec![ASTNodeOrToken::Token(tok(TokenType::Number, "2"))],
        );
        let root = wrap_node(
            "root",
            vec![
                ASTNodeOrToken::Token(tok(TokenType::Number, "1")),
                ASTNodeOrToken::Node(inner),
                ASTNodeOrToken::Token(tok(TokenType::Number, "3")),
            ],
        );
        let values: Vec<String> = collect_tokens(&root, None).into_iter().map(|t| t.value).collect();
        assert_eq!(values, vec!["1".to_string(), "2".to_string(), "3".to_string()]);
    }

    #[test]
    fn collect_tokens_respects_type_filter() {
        let root = wrap_node(
            "root",
            vec![
                ASTNodeOrToken::Token(tok(TokenType::Number, "1")),
                ASTNodeOrToken::Token(tok(TokenType::Plus, "+")),
                ASTNodeOrToken::Token(tok(TokenType::Number, "2")),
            ],
        );
        let numbers = collect_tokens(&root, Some("NUMBER"));
        assert_eq!(numbers.len(), 2);
        assert_eq!(numbers[0].value, "1");
        assert_eq!(numbers[1].value, "2");
    }

    /// Regression guard for the `/security-review` CWE-674 finding: both
    /// `find_nodes` and `collect_tokens` are public entry points reachable
    /// on a raw, caller-constructed `GrammarASTNode` -- not only trees
    /// produced by `GrammarParser::parse`'s own depth-capped recursion.
    /// Before the iterative rewrite, a pathologically deep hand-built tree
    /// handed straight to either function would overflow the *native*
    /// call stack -- an uncatchable crash, not a recoverable error. This
    /// builds a tree far deeper than any recursive implementation could
    /// survive on a default-stack thread and proves both functions still
    /// complete cleanly and correctly.
    #[test]
    fn find_nodes_and_collect_tokens_survive_pathologically_deep_trees_on_default_stack() {
        let handle = std::thread::spawn(|| {
            let mut inner = leaf_node("target", tok(TokenType::Number, "42"));
            for _ in 0..50_000 {
                inner = wrap_node("wrapper", vec![ASTNodeOrToken::Node(inner)]);
            }
            // Rename the outermost level so it's uniquely findable and
            // distinct from the 50,000 "wrapper" levels beneath it --
            // this is what lets the assertion below match *once*, at the
            // root, rather than at every level (matching "wrapper" itself
            // would clone an ever-shrinking suffix of the chain 50,000
            // times over, an O(n^2) blowup that has nothing to do with
            // what this test is actually checking).
            // (`GrammarASTNode` implements `Drop`, so its fields cannot be
            // destructured by move; take the children out instead.)
            let root = GrammarASTNode {
                rule_name: "root_of_deep_tree".to_string(),
                children: std::mem::take(&mut inner.children),
                start_line: inner.start_line,
                start_column: inner.start_column,
                end_line: inner.end_line,
                end_column: inner.end_column,
            };

            let matches = find_nodes(&root, "target");
            assert_eq!(matches.len(), 1, "the one deeply-buried target node must still be found");

            let tokens = collect_tokens(&root, None);
            assert_eq!(tokens.len(), 1);
            assert_eq!(tokens[0].value, "42");

            // The regression this specifically guards: `/security-review`
            // found that the traversal-only fix above still overflowed
            // the native stack via `GrammarASTNode`'s recursive derived
            // `Clone`, reached through `find_nodes`'s own `results.push`
            // whenever a match sits near the *root* of a deep tree (an
            // ordinary usage pattern, not a contrived edge case) --
            // matching a single leaf near the bottom, as the assertion
            // above does, never exercised that path. This one does: it
            // matches the root itself, forcing a clone of the entire
            // 50,000-level subtree beneath it.
            let root_matches = find_nodes(&root, "root_of_deep_tree");
            assert_eq!(root_matches.len(), 1);
            // The clone must be a faithful, fully-structured deep copy,
            // not just "didn't crash" -- re-run find_nodes/collect_tokens
            // on the CLONED copy and confirm they see the same buried
            // leaf the original did.
            assert_eq!(find_nodes(&root_matches[0], "target").len(), 1);
            assert_eq!(collect_tokens(&root_matches[0], None)[0].value, "42");

            // Deliberately leak both trees rather than let them drop
            // normally. This is testing `find_nodes`/`collect_tokens`
            // (and the `Clone`-avoiding helper they now use) specifically,
            // not `GrammarASTNode`'s ordinary compiler-generated `Drop`
            // glue -- which, being itself a plain recursive walk of the
            // same nested `Vec<ASTNodeOrToken>` structure, independently
            // overflows the native stack on a tree this deep. That's a
            // real, separate CWE-674-shaped gap (discovered while writing
            // this test), logged as its own follow-up rather than fixed
            // here or silently worked around by shrinking this test's
            // depth to hide it.
            std::mem::forget(root);
            std::mem::forget(root_matches);
        });
        handle
            .join()
            .expect("find_nodes/collect_tokens must not overflow the native stack on deep input");
    }

    // -----------------------------------------------------------------------
    // Integration: parser with lexer output
    // -----------------------------------------------------------------------

    #[test]
    fn test_grammar_parser_with_lexer() {
        let source = "1 + 2";
        let mut lexer = lexer::tokenizer::Lexer::new(source, None);
        let tokens = lexer.tokenize().unwrap();
        let grammar = simple_grammar();
        let mut parser = GrammarParser::new(tokens, grammar);
        let result = parser.parse().unwrap();
        assert_eq!(result.rule_name, "expression");
        assert_eq!(result.children.len(), 3);
    }

    // -----------------------------------------------------------------------
    // Packrat memoization
    // -----------------------------------------------------------------------

    #[test]
    fn test_packrat_memoization() {
        // Parse the same input twice to exercise memo cache.
        // The grammar has alternation that can cause re-parsing of the same
        // rule at the same position.
        let grammar = ParserGrammar {
            rules: vec![
                GrammarRule {
                    name: "start".to_string(),
                    body: GrammarElement::Alternation {
                        choices: vec![
                            // First alternative: NUMBER PLUS NUMBER
                            GrammarElement::Sequence {
                                elements: vec![
                                    GrammarElement::RuleReference { name: "atom".to_string() },
                                    GrammarElement::TokenReference { name: "PLUS".to_string() },
                                    GrammarElement::RuleReference { name: "atom".to_string() },
                                ],
                            },
                            // Second alternative: just an atom
                            GrammarElement::RuleReference { name: "atom".to_string() },
                        ],
                    },
                    line_number: 1,
                },
                GrammarRule {
                    name: "atom".to_string(),
                    body: GrammarElement::TokenReference { name: "NUMBER".to_string() },
                    line_number: 2,
                },
            ],
            version: 0,
        };

        let tokens = vec![
            tok(TokenType::Number, "1"),
            tok(TokenType::Plus, "+"),
            tok(TokenType::Number, "2"),
            tok(TokenType::Eof, ""),
        ];

        let mut parser = GrammarParser::new(tokens, grammar);
        let result = parser.parse().unwrap();
        assert_eq!(result.rule_name, "start");
        // Memo should have been populated.
        assert!(!parser.memo.is_empty());
    }

    // -----------------------------------------------------------------------
    // Angle-bracket split undo on backtrack (`/security-review` round 2)
    // -----------------------------------------------------------------------

    /// A failed `Alternation` arm that triggers an angle-bracket split
    /// must not leave the mutated (shorter) token behind for a sibling
    /// arm that expects the original merged token. `/security-review`
    /// (round 2) demonstrated this concretely with exactly this grammar
    /// shape before `restore_to`/`split_undo_log` existed: `choiceA`
    /// (`GREATER_THAN IMPOSSIBLE`) matches `GREATER_THAN` by splitting the
    /// `RIGHT_SHIFT`-typed `">>"` token, then fails on the nonexistent
    /// `IMPOSSIBLE` token and backtracks; `choiceB` (`RIGHT_SHIFT`) must
    /// then see the token exactly as it was before `choiceA` ever ran.
    #[test]
    fn failed_alternation_arm_undoes_its_own_angle_bracket_split() {
        let grammar = ParserGrammar {
            rules: vec![GrammarRule {
                name: "start".to_string(),
                body: GrammarElement::Alternation {
                    choices: vec![
                        GrammarElement::Sequence {
                            elements: vec![
                                GrammarElement::TokenReference { name: "GREATER_THAN".to_string() },
                                GrammarElement::TokenReference { name: "IMPOSSIBLE".to_string() },
                            ],
                        },
                        GrammarElement::TokenReference { name: "RIGHT_SHIFT".to_string() },
                    ],
                },
                line_number: 1,
            }],
            version: 0,
        };

        let tokens = vec![
            tok_named(TokenType::Name, ">>", "RIGHT_SHIFT"),
            tok(TokenType::Eof, ""),
        ];

        let mut parser = GrammarParser::new(tokens, grammar);
        let result = parser.parse().unwrap();
        assert_eq!(result.rule_name, "start");
        // The surviving match is choiceB: a single, whole ">>" token, not
        // the split-off ">" choiceA would have produced.
        let matched_values: Vec<String> = collect_tokens(&result, None)
            .iter()
            .map(|t| t.value.clone())
            .collect();
        assert_eq!(matched_values, vec![">>".to_string()]);
    }

    /// Same shape as above, but through a `PositiveLookahead` — documented
    /// as "consume no input," which must include not leaving a mutated
    /// token behind either. `/security-review` named this construct
    /// explicitly: syntactic disambiguation between "this closes a
    /// generic-argument list" and "this is a real shift/comparison
    /// operator" is exactly what lookahead predicates are for.
    #[test]
    fn positive_lookahead_undoes_its_own_angle_bracket_split() {
        let grammar = ParserGrammar {
            rules: vec![GrammarRule {
                name: "start".to_string(),
                body: GrammarElement::Sequence {
                    elements: vec![
                        GrammarElement::PositiveLookahead {
                            element: Box::new(GrammarElement::TokenReference {
                                name: "GREATER_THAN".to_string(),
                            }),
                        },
                        GrammarElement::TokenReference { name: "RIGHT_SHIFT".to_string() },
                    ],
                },
                line_number: 1,
            }],
            version: 0,
        };

        let tokens = vec![
            tok_named(TokenType::Name, ">>", "RIGHT_SHIFT"),
            tok(TokenType::Eof, ""),
        ];

        let mut parser = GrammarParser::new(tokens, grammar);
        let result = parser.parse().unwrap();
        let matched_values: Vec<String> = collect_tokens(&result, None)
            .iter()
            .map(|t| t.value.clone())
            .collect();
        assert_eq!(matched_values, vec![">>".to_string()]);
    }

    /// Regression guard for a panic `/security-review` (round 3) found in
    /// the split path itself: once `self.pos` runs past the end of the
    /// token stream, `current()` falls back to *reading* the last token
    /// without moving `self.pos` there, but the (pre-fix) split branch
    /// still *wrote* to `self.tokens[self.pos]` using the raw,
    /// out-of-range `self.pos` — an index-out-of-bounds panic. This
    /// repo's own Java/C# pipelines always append a trailing EOF token
    /// first, so the guard never fires in practice today, but
    /// `GrammarParser` is a public, reusable engine with no enforced
    /// "must end in EOF" precondition. This grammar deliberately omits an
    /// EOF token to reach that state directly.
    #[test]
    fn split_past_end_of_token_stream_does_not_panic() {
        let grammar = ParserGrammar {
            rules: vec![GrammarRule {
                name: "start".to_string(),
                body: GrammarElement::Sequence {
                    elements: vec![
                        GrammarElement::TokenReference { name: "RIGHT_SHIFT".to_string() },
                        GrammarElement::TokenReference { name: "GREATER_THAN".to_string() },
                    ],
                },
                line_number: 1,
            }],
            version: 0,
        };

        // No trailing EOF token -- after matching RIGHT_SHIFT, self.pos
        // runs past the end of this single-token stream.
        let tokens = vec![tok_named(TokenType::Name, ">>", "RIGHT_SHIFT")];

        let mut parser = GrammarParser::new(tokens, grammar);
        // Must fail cleanly (no second token to close with), not panic.
        assert!(parser.parse().is_err());
    }

    // -----------------------------------------------------------------------
    // String-based token types
    // -----------------------------------------------------------------------

    #[test]
    fn test_string_token_types() {
        // Use custom token type names that don't map to TokenType variants.
        let grammar = ParserGrammar {
            rules: vec![GrammarRule {
                name: "expr".to_string(),
                body: GrammarElement::Sequence {
                    elements: vec![
                        GrammarElement::TokenReference { name: "INT".to_string() },
                        GrammarElement::TokenReference { name: "PLUS".to_string() },
                        GrammarElement::TokenReference { name: "INT".to_string() },
                    ],
                },
                line_number: 1,
            }],
            version: 0,
        };

        let tokens = vec![
            tok_named(TokenType::Name, "1", "INT"),
            tok(TokenType::Plus, "+"),
            tok_named(TokenType::Name, "2", "INT"),
            tok(TokenType::Eof, ""),
        ];

        let mut parser = GrammarParser::new(tokens, grammar);
        let result = parser.parse().unwrap();
        assert_eq!(result.rule_name, "expr");
        assert_eq!(result.children.len(), 3);
    }

    // -----------------------------------------------------------------------
    // Significant newlines
    // -----------------------------------------------------------------------

    #[test]
    fn test_significant_newlines_detected() {
        // A grammar that references NEWLINE should be detected as
        // newlines-significant.
        let grammar = ParserGrammar {
            rules: vec![GrammarRule {
                name: "file".to_string(),
                body: GrammarElement::Sequence {
                    elements: vec![
                        GrammarElement::TokenReference { name: "NAME".to_string() },
                        GrammarElement::TokenReference { name: "NEWLINE".to_string() },
                    ],
                },
                line_number: 1,
            }],
            version: 0,
        };

        let parser = GrammarParser::new(vec![], grammar);
        assert!(parser.is_newlines_significant());
    }

    #[test]
    fn test_insignificant_newlines_detected() {
        // A grammar without NEWLINE references should not be significant.
        let parser = GrammarParser::new(vec![], simple_grammar());
        assert!(!parser.is_newlines_significant());
    }

    // -----------------------------------------------------------------------
    // Furthest failure tracking
    // -----------------------------------------------------------------------

    #[test]
    fn test_furthest_failure_error_message() {
        // When parsing fails, the error should report what was expected
        // at the furthest position reached.
        let tokens = vec![
            tok(TokenType::Number, "1"),
            tok(TokenType::Name, "x"),  // Invalid: expected PLUS or EOF
            tok(TokenType::Eof, ""),
        ];

        let grammar = simple_grammar();
        let mut parser = GrammarParser::new(tokens, grammar);
        let err = parser.parse().unwrap_err();
        // The error should mention what was expected.
        assert!(err.message.contains("Expected") || err.message.contains("Unexpected"));
    }

    #[test]
    fn test_furthest_failure_expectations_are_deduplicated() {
        // Two alternatives that expect the exact same token type at the same
        // furthest position (a contrived but valid grammar: NUMBER | NUMBER)
        // both call `record_failure("NUMBER")` when a NAME token shows up
        // instead. `record_failure`'s dedup check (`!v.iter().any(|s| s ==
        // expected)`, changed from an allocate-then-`Vec::contains` check
        // during a performance pass) must still record "NUMBER" only once,
        // not once per failing alternative.
        let grammar = ParserGrammar {
            rules: vec![GrammarRule {
                name: "value".to_string(),
                body: GrammarElement::Alternation {
                    choices: vec![
                        GrammarElement::TokenReference { name: "NUMBER".to_string() },
                        GrammarElement::TokenReference { name: "NUMBER".to_string() },
                    ],
                },
                line_number: 1,
            }],
            version: 0,
        };

        let tokens = vec![tok(TokenType::Name, "x"), tok(TokenType::Eof, "")];
        let mut parser = GrammarParser::new(tokens, grammar);
        let err = parser.parse().unwrap_err();
        // "NUMBER" must appear exactly once in the message, not duplicated
        // ("NUMBER or NUMBER") the way an un-deduplicated list would render.
        assert_eq!(
            err.message.matches("NUMBER").count(),
            1,
            "expected \"NUMBER\" to appear exactly once (deduplicated), got: {}",
            err.message
        );
    }

    // -----------------------------------------------------------------------
    // Starlark-like pipeline test
    // -----------------------------------------------------------------------

    #[test]
    fn test_starlark_pipeline() {
        // End-to-end: lex with grammar lexer, then parse with grammar parser.
        use grammar_tools::token_grammar::parse_token_grammar;
        use grammar_tools::parser_grammar::parse_parser_grammar;
        use lexer::grammar_lexer::GrammarLexer;

        let token_source = r#"
NAME = /[a-zA-Z_][a-zA-Z0-9_]*/
NUMBER = /[0-9]+/
EQUALS = "="
PLUS = "+"
"#;
        let grammar_source = r#"
program    = { statement } ;
statement  = assignment ;
assignment = NAME EQUALS expression ;
expression = term { PLUS term } ;
term       = NUMBER | NAME ;
"#;

        let token_grammar = parse_token_grammar(token_source).unwrap();
        let parser_grammar = parse_parser_grammar(grammar_source).unwrap();

        let tokens = GrammarLexer::new("x = 1 + 2", &token_grammar)
            .tokenize()
            .unwrap();

        let mut parser = GrammarParser::new(tokens, parser_grammar);
        let ast = parser.parse().unwrap();
        assert_eq!(ast.rule_name, "program");
    }

    // -----------------------------------------------------------------------
    // Trace mode
    // -----------------------------------------------------------------------

    #[test]
    fn test_trace_mode_parse_succeeds() {
        // new_with_trace(trace=true) must parse correctly — the same result
        // as new() with trace=false. Trace output goes to stderr so it does
        // not affect the return value.
        let tokens = vec![
            tok(TokenType::Number, "7"),
            tok(TokenType::Eof, ""),
        ];
        let grammar = simple_grammar();
        let mut parser = GrammarParser::new_with_trace(tokens, grammar, true);
        let result = parser.parse();
        assert!(result.is_ok(), "trace mode must not affect parse correctness");
        assert_eq!(result.unwrap().rule_name, "expression");
    }

    #[test]
    fn test_trace_mode_no_panic_on_failure() {
        // When the input does not match the grammar, trace mode must not panic.
        // The error is the same as without trace mode.
        let tokens = vec![
            tok(TokenType::Plus, "+"), // Does not match `NUMBER`
            tok(TokenType::Eof, ""),
        ];
        let grammar = simple_grammar();
        let mut parser = GrammarParser::new_with_trace(tokens, grammar, true);
        let result = parser.parse();
        assert!(result.is_err(), "invalid input should still produce an error in trace mode");
    }

    #[test]
    fn test_trace_mode_addition() {
        // Trace mode works correctly for a multi-token sequence.
        let tokens = vec![
            tok(TokenType::Number, "1"),
            tok(TokenType::Plus, "+"),
            tok(TokenType::Number, "2"),
            tok(TokenType::Eof, ""),
        ];
        let grammar = simple_grammar();
        let mut parser = GrammarParser::new_with_trace(tokens, grammar, true);
        let result = parser.parse().unwrap();
        assert_eq!(result.rule_name, "expression");
        // expression expands to: term + term = NUMBER "+" NUMBER
        // children: the NUMBER node, the Plus token, the NUMBER node.
        assert_eq!(result.children.len(), 3);
    }

    // -----------------------------------------------------------------------
    // Recursion-depth guard (DoS protection)
    // -----------------------------------------------------------------------

    /// A right-recursive grouping grammar:
    ///
    /// ```text
    /// group = "(" group ")" | NUMBER ;
    /// ```
    ///
    /// Each `(` forces one more level of `group` recursion, so an input of
    /// `N` open parens recurses `N` deep — exactly the nesting shape that
    /// overflows the native stack without a depth guard.
    fn nested_group_grammar() -> ParserGrammar {
        ParserGrammar {
            rules: vec![GrammarRule {
                name: "group".to_string(),
                body: GrammarElement::Alternation {
                    choices: vec![
                        GrammarElement::Sequence {
                            elements: vec![
                                GrammarElement::Literal { value: "(".to_string() },
                                GrammarElement::RuleReference { name: "group".to_string() },
                                GrammarElement::Literal { value: ")".to_string() },
                            ],
                        },
                        GrammarElement::TokenReference { name: "NUMBER".to_string() },
                    ],
                },
                line_number: 1,
            }],
            version: 0,
        }
    }

    /// Build the token stream for `n` nested parens around a `0`:
    /// `( ( … ( 0 ) … ) )`.
    fn nested_paren_tokens(n: usize) -> Vec<Token> {
        let mut tokens = Vec::with_capacity(2 * n + 2);
        for _ in 0..n {
            tokens.push(tok(TokenType::LParen, "("));
        }
        tokens.push(tok(TokenType::Number, "0"));
        for _ in 0..n {
            tokens.push(tok(TokenType::RParen, ")"));
        }
        tokens.push(tok(TokenType::Eof, ""));
        tokens
    }

    /// Deeply-nested input must produce a recoverable `GrammarParseError`
    /// ("input nests deeper than the supported limit") instead of overflowing
    /// the native stack (an uncatchable abort).
    ///
    /// We build a few thousand nested parens — far past `DEFAULT_MAX_RULE_DEPTH`
    /// — and parse on a worker thread with a generous 32 MiB stack. The large
    /// stack is deliberate: it guarantees the *guard* is what stops the
    /// recursion, not the stack running out, so the test is deterministic on
    /// any default-stack test runner. (Without the guard this same input would
    /// segfault even on this larger stack once it nested deep enough.)
    #[test]
    fn test_deeply_nested_input_returns_error_not_overflow() {
        let handle = std::thread::Builder::new()
            .name("parser-depth-guard-regression".to_string())
            .stack_size(32 * 1024 * 1024)
            .spawn(|| {
                let grammar = nested_group_grammar();
                let tokens = nested_paren_tokens(5000);
                // The guard is opt-in (`new()` is unlimited), so a caller that
                // wants the DoS backstop dials it in with `with_max_depth`.
                let mut parser =
                    GrammarParser::new(tokens, grammar).with_max_depth(DEFAULT_MAX_RULE_DEPTH);
                let result = parser.parse();
                let err = result.expect_err(
                    "deeply-nested input must fail with an error, not parse or crash",
                );
                assert!(
                    err.message.contains("nests deeper than the supported limit"),
                    "expected a depth-limit error, got: {err}"
                );
            })
            .expect("failed to spawn worker thread");
        handle
            .join()
            .expect("depth guard must keep the worker thread from crashing");
    }

    /// Input that nests *exactly up to* the cap still parses cleanly — the
    /// guard only trips when we would recurse *past* the limit, so legal
    /// not-quite-as-deep input is unaffected. Uses a lowered cap so the test
    /// stays cheap. This is the no-regression half of the guard's contract.
    #[test]
    fn test_nesting_up_to_cap_still_parses() {
        // group recursion depth for n parens is n+1 (n group→group steps plus
        // the final NUMBER alternative is reached within the n-th group). With
        // a cap of 64, 60 parens stays safely under the limit.
        let grammar = nested_group_grammar();
        let tokens = nested_paren_tokens(60);
        let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(64);
        let result = parser.parse();
        assert!(
            result.is_ok(),
            "input within the depth cap must parse, got: {:?}",
            result.err()
        );
        assert_eq!(result.unwrap().rule_name, "group");
    }

    /// Lowering the cap makes the guard trip on correspondingly shallower
    /// input, and the error is the precise depth-limit message. This pins the
    /// guard's behaviour without needing thousands of tokens or a big stack.
    #[test]
    fn test_low_cap_trips_depth_guard() {
        let grammar = nested_group_grammar();
        // 200 parens is well past a cap of 32.
        let tokens = nested_paren_tokens(200);
        let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(32);
        let err = parser.parse().expect_err("nesting past the cap must error");
        assert!(
            err.message.contains("nests deeper than the supported limit"),
            "expected depth-limit error, got: {err}"
        );
    }

    /// A caller that opts into [`DEFAULT_MAX_RULE_DEPTH`] must have the guard
    /// trip *before* the native stack overflows on a default-stack thread —
    /// otherwise a production caller (e.g. closurec) on an ordinary thread
    /// would still crash. We parse far-too-deep input on a worker thread with
    /// **no** `stack_size` override (the same ~2 MiB a default thread / the
    /// test runner gets). If the guard did not fire in time, the thread would
    /// overflow and `join()` would return `Err`; a clean parse-`Err` here
    /// proves the recommended opt-in cap sits safely below the overflow point
    /// on the default stack. (Empirically this implementation overflows around
    /// depth ~200 in a debug build on the default stack, so the cap of 128
    /// leaves comfortable headroom.)
    #[test]
    fn test_opt_in_cap_trips_before_overflow_on_default_stack() {
        let handle = std::thread::spawn(|| {
            let grammar = nested_group_grammar();
            let tokens = nested_paren_tokens(5000);
            let mut parser =
                GrammarParser::new(tokens, grammar).with_max_depth(DEFAULT_MAX_RULE_DEPTH);
            let err = parser
                .parse()
                .expect_err("deeply-nested input must error, not crash");
            assert!(
                err.message.contains("nests deeper than the supported limit"),
                "expected depth-limit error, got: {err}"
            );
        });
        handle
            .join()
            .expect("opt-in cap must trip BEFORE native overflow on default stack");
    }

    #[test]
    fn test_trace_false_same_as_new() {
        // new_with_trace(trace=false) is identical in behaviour to new().
        let tokens = vec![
            tok(TokenType::Number, "99"),
            tok(TokenType::Eof, ""),
        ];
        let g1 = simple_grammar();
        let g2 = simple_grammar();
        let mut p1 = GrammarParser::new(tokens.clone(), g1);
        let mut p2 = GrammarParser::new_with_trace(tokens, g2, false);
        let r1 = p1.parse().unwrap();
        let r2 = p2.parse().unwrap();
        assert_eq!(r1.rule_name, r2.rule_name);
        assert_eq!(r1.children.len(), r2.children.len());
    }

    // -----------------------------------------------------------------------
    // Shared memo nodes: a memo hit and bottom-up positions
    // -----------------------------------------------------------------------

    fn tok_at(type_: TokenType, value: &str, line: usize, column: usize) -> Token {
        Token { cv: None, type_, value: value.to_string(), line, column, type_name: None, flags: None }
    }

    #[test]
    fn memo_hit_yields_the_same_tree_as_a_fresh_parse() {
        // `start`'s first choice parses `item` at 0, then fails on the
        // missing `+`; the second choice finds `item` at 0 in the memo.
        let grammar = grammar_tools::parser_grammar::parse_parser_grammar(
            "start = item PLUS | item ; item = NUMBER ;",
        )
        .unwrap();
        let tokens = vec![tok_at(TokenType::Number, "7", 2, 3), tok_at(TokenType::Eof, "", 2, 4)];
        let mut parser = GrammarParser::new(tokens, grammar);
        let tree = parser.parse().unwrap();

        assert_eq!(tree.rule_name, "start");
        let [ASTNodeOrToken::Node(item)] = tree.children.as_slice() else {
            panic!("start should hold one item: {tree:?}");
        };
        assert_eq!(item.rule_name, "item");
        assert_eq!(item.token().map(|token| token.value.as_str()), Some("7"));
        assert_eq!((tree.start_line, tree.start_column), (Some(2), Some(3)));
        assert_eq!((tree.end_line, tree.end_column), (Some(2), Some(3)));
        let item_index = parser.rules["item"].index;
        assert!(parser.memo[&(item_index, 0)].node.is_some(), "item at 0 is memoised");
    }

    #[test]
    fn positions_skip_children_that_hold_no_token() {
        // `gap` matches nothing, so it has no position, and `start` takes its
        // span from the tokens on either side of it.
        let grammar = grammar_tools::parser_grammar::parse_parser_grammar(
            "start = gap NUMBER gap NAME gap ; gap = [ PLUS ] ;",
        )
        .unwrap();
        let tokens = vec![
            tok_at(TokenType::Number, "1", 1, 5),
            tok_at(TokenType::Name, "x", 3, 9),
            tok_at(TokenType::Eof, "", 3, 10),
        ];
        let tree = GrammarParser::new(tokens, grammar).parse().unwrap();

        let ASTNodeOrToken::Node(gap) = &tree.children[0] else {
            panic!("first child is the empty gap");
        };
        assert!(gap.children.is_empty());
        assert_eq!((gap.start_line, gap.end_line), (None, None));
        assert_eq!((tree.start_line, tree.start_column), (Some(1), Some(5)));
        assert_eq!((tree.end_line, tree.end_column), (Some(3), Some(9)));
    }

    /// A chain of zero-width rules that doubles at each level shares one
    /// memoized node per level, so the parse itself is cheap, but its owned
    /// copy would hold 2⁴⁰ nodes. The tree budget refuses it before any
    /// copying, promptly.
    #[test]
    fn an_exponentially_shared_empty_tree_is_refused_before_copying() {
        use grammar_tools::parser_grammar::parse_parser_grammar;
        let mut source = String::from("start = z40 ;\nz1 = [ X ] ;\n");
        for level in 2..=40 {
            source.push_str(&format!("z{level} = z{prev} z{prev} ;\n", prev = level - 1));
        }
        let grammar = parse_parser_grammar(&source).unwrap();
        let started = std::time::Instant::now();
        let err = GrammarParser::new(vec![tok(TokenType::Eof, "")], grammar)
            .parse()
            .unwrap_err();
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "took {:?}", started.elapsed());
        assert!(err.message.starts_with("parse tree too large:"), "{}", err.message);
        assert!(err.message.contains("for 1 input tokens"), "{}", err.message);
    }

    /// The same shape, kept small, is an ordinary parse: sharing alone is
    /// not refused, only an expansion past the budget.
    #[test]
    fn a_small_shared_empty_tree_still_parses() {
        use grammar_tools::parser_grammar::parse_parser_grammar;
        let mut source = String::from("start = z8 ;\nz1 = [ X ] ;\n");
        for level in 2..=8 {
            source.push_str(&format!("z{level} = z{prev} z{prev} ;\n", prev = level - 1));
        }
        let grammar = parse_parser_grammar(&source).unwrap();
        let ast = GrammarParser::new(vec![tok(TokenType::Eof, "")], grammar).parse().unwrap();
        // start + z8 + 2·z7 + … + 128·z1 = 1 + (2⁸ − 1) nodes.
        fn count(node: &GrammarASTNode) -> usize {
            1 + node
                .children
                .iter()
                .map(|c| match c {
                    ASTNodeOrToken::Node(n) => count(n),
                    ASTNodeOrToken::Token(_) => 1,
                })
                .sum::<usize>()
        }
        assert_eq!(count(&ast), 256);
    }

    // -----------------------------------------------------------------------
    // LGE-PARSER-DEPTH: depth exhaustion must fail the WHOLE parse
    // -----------------------------------------------------------------------

    /// `start = group | { "(" | NUMBER | ")" } ;` plus the right-recursive
    /// `group` rule. The first alternative recurses once per paren; the second
    /// is a lenient catch-all that matches any paren/number soup.
    fn lenient_fallback_grammar() -> ParserGrammar {
        let mut g = nested_group_grammar();
        let lenient = GrammarElement::Repetition {
            element: Box::new(GrammarElement::Alternation {
                choices: vec![
                    GrammarElement::Literal { value: "(".to_string() },
                    GrammarElement::TokenReference { name: "NUMBER".to_string() },
                    GrammarElement::Literal { value: ")".to_string() },
                ],
            }),
        };
        g.rules.insert(
            0,
            GrammarRule {
                name: "start".to_string(),
                body: GrammarElement::Alternation {
                    choices: vec![
                        GrammarElement::RuleReference { name: "group".to_string() },
                        lenient,
                    ],
                },
                line_number: 1,
            },
        );
        g
    }

    /// Regression: an alternative that exhausts the depth cap used to be
    /// silently replaced by a lenient later alternative, so `parse()` returned
    /// `Ok` with a different tree. It must be an error.
    #[test]
    fn test_depth_exhaustion_in_one_alternative_fails_whole_parse() {
        let tokens = nested_paren_tokens(200);
        let mut parser =
            GrammarParser::new(tokens, lenient_fallback_grammar()).with_max_depth(32);
        let err = parser
            .parse()
            .expect_err("depth exhaustion must not be masked by a lenient alternative");
        assert!(err.is_depth_exceeded(), "wrong error: {err}");
        assert!(err.message.contains(DEPTH_EXCEEDED_MESSAGE), "{err}");
    }

    /// Control: within the cap the first alternative succeeds normally, and
    /// without any cap the lenient grammar parses deep input fine.
    #[test]
    fn test_depth_within_cap_still_parses_with_fallback_grammar() {
        let ok = GrammarParser::new(nested_paren_tokens(5), lenient_fallback_grammar())
            .with_max_depth(64)
            .parse();
        assert!(ok.is_ok(), "{ok:?}");
        let ok = GrammarParser::new(nested_paren_tokens(200), lenient_fallback_grammar()).parse();
        assert!(ok.is_ok(), "{ok:?}");
    }

    /// A syntax error whose echoed source token contains the depth-refusal
    /// text must NOT be classified as a depth refusal: the flag is
    /// structural, not a substring match on the message.
    #[test]
    fn test_marker_text_in_source_is_not_depth_exceeded() {
        let mut tokens = vec![tok(
            TokenType::String,
            "input nests deeper than the supported limit",
        )];
        tokens.push(tok(TokenType::Eof, ""));
        let err = GrammarParser::new(tokens, nested_group_grammar())
            .parse()
            .expect_err("a string token is not a group");
        assert!(!err.is_depth_exceeded(), "misclassified: {err}");

        let deep = GrammarParser::new(nested_paren_tokens(200), nested_group_grammar())
            .with_max_depth(32)
            .parse()
            .expect_err("deep input");
        assert!(deep.is_depth_exceeded());
    }

    /// `start = { group } ;` over the right-recursive `group` rule.
    fn repeated_group_grammar() -> ParserGrammar {
        let mut g = nested_group_grammar();
        g.rules.insert(
            0,
            GrammarRule {
                name: "start".to_string(),
                body: GrammarElement::Repetition {
                    element: Box::new(GrammarElement::RuleReference {
                        name: "group".to_string(),
                    }),
                },
                line_number: 1,
            },
        );
        g
    }

    fn sibling_groups(count: usize, deep_at: Option<usize>) -> Vec<Token> {
        let mut tokens = Vec::new();
        for i in 0..count {
            let parens = if deep_at == Some(i) { 3 } else { 1 };
            for _ in 0..parens {
                tokens.push(tok(TokenType::LParen, "("));
            }
            tokens.push(tok(TokenType::Number, "0"));
            for _ in 0..parens {
                tokens.push(tok(TokenType::RParen, ")"));
            }
        }
        tokens.push(tok(TokenType::Eof, ""));
        tokens
    }

    /// Depth is *nesting*, not a running total: 5000 sibling groups must parse
    /// under a tiny cap and leave the depth counter back at zero.
    #[test]
    fn test_long_flat_repetition_does_not_accumulate_depth() {
        let mut parser = GrammarParser::new(sibling_groups(5000, None), repeated_group_grammar())
            .with_max_depth(3);
        parser.parse().expect("flat siblings never exceed depth 3");
        assert_eq!(parser.depth, 0, "depth must be restored after parsing");
        assert!(!parser.depth_exceeded);

        // Control: one over-deep sibling in the middle must fail closed.
        let mut parser =
            GrammarParser::new(sibling_groups(5000, Some(2500)), repeated_group_grammar())
                .with_max_depth(3);
        let err = parser.parse().expect_err("one over-deep sibling must fail");
        assert!(err.is_depth_exceeded(), "{err}");
    }

    // -----------------------------------------------------------------------
    // Provable failure at the cap (memo / left recursion / FIRST set)
    // -----------------------------------------------------------------------

    fn rule(name: &str, body: GrammarElement) -> GrammarRule {
        GrammarRule { name: name.to_string(), body, line_number: 1 }
    }
    fn lit(v: &str) -> GrammarElement {
        GrammarElement::Literal { value: v.to_string() }
    }
    fn tokref(n: &str) -> GrammarElement {
        GrammarElement::TokenReference { name: n.to_string() }
    }
    fn rref(n: &str) -> GrammarElement {
        GrammarElement::RuleReference { name: n.to_string() }
    }
    fn seq(elements: Vec<GrammarElement>) -> GrammarElement {
        GrammarElement::Sequence { elements }
    }
    fn alt(choices: Vec<GrammarElement>) -> GrammarElement {
        GrammarElement::Alternation { choices }
    }
    fn opt(e: GrammarElement) -> GrammarElement {
        GrammarElement::Optional { element: Box::new(e) }
    }
    fn rep(e: GrammarElement) -> GrammarElement {
        GrammarElement::Repetition { element: Box::new(e) }
    }

    /// `deep = "(" deep ")" | NUMBER ;  soup = { "(" | NUMBER | ")" } ;`
    fn deep_and_soup(start: GrammarElement) -> ParserGrammar {
        ParserGrammar {
            rules: vec![
                rule("start", start),
                rule(
                    "deep",
                    alt(vec![seq(vec![lit("("), rref("deep"), lit(")")]), tokref("NUMBER")]),
                ),
                rule("soup", rep(alt(vec![lit("("), tokref("NUMBER"), lit(")")]))),
            ],
            version: 0,
        }
    }

    /// `start = [ deep ] soup`: the optional is refused at the cap, soup
    /// would happily match the same text. Must fail closed, not fall through.
    #[test]
    fn test_optional_refusal_then_lenient_soup_fails_closed() {
        let g = deep_and_soup(seq(vec![opt(rref("deep")), rref("soup")]));
        let err = GrammarParser::new(nested_paren_tokens(200), g)
            .with_max_depth(32)
            .parse()
            .expect_err("must fail closed");
        assert!(err.is_depth_exceeded(), "{err}");
    }

    /// `start = !deep soup`: a refusal inside a negative lookahead would make
    /// the predicate "succeed". Must fail closed.
    #[test]
    fn test_negative_lookahead_refusal_fails_closed() {
        let g = deep_and_soup(seq(vec![
            GrammarElement::NegativeLookahead { element: Box::new(rref("deep")) },
            rref("soup"),
        ]));
        let err = GrammarParser::new(nested_paren_tokens(200), g)
            .with_max_depth(32)
            .parse()
            .expect_err("must fail closed");
        assert!(err.is_depth_exceeded(), "{err}");
    }

    /// `start = f ; f = NAME "(" [ args ] ")" ; args = l1 { "," l1 }` with a
    /// ladder under `args`. Probing `args` at `)` used to be refused at the
    /// cap although `)` cannot start it.
    fn call_ladder_grammar() -> ParserGrammar {
        ParserGrammar {
            rules: vec![
                rule("start", rref("f")),
                rule("f", seq(vec![tokref("NAME"), lit("("), opt(rref("args")), lit(")")])),
                rule("args", rref("l1")),
                rule("l1", rref("l2")),
                rule("l2", rref("l3")),
                rule("l3", rref("atom")),
                rule("atom", alt(vec![tokref("NUMBER"), rref("f")])),
            ],
            version: 0,
        }
    }

    fn nested_calls(n: usize) -> Vec<Token> {
        let mut tokens = Vec::new();
        for _ in 0..n {
            tokens.push(tok(TokenType::Name, "f"));
            tokens.push(tok(TokenType::LParen, "("));
        }
        for _ in 0..n {
            tokens.push(tok(TokenType::RParen, ")"));
        }
        tokens.push(tok(TokenType::Eof, ""));
        tokens
    }

    /// Each nesting level costs 6 frames (f, args, l1, l2, l3, atom). With
    /// n = 4 the innermost `f()` probes `args` at exactly depth 20 == cap.
    #[test]
    fn test_empty_optional_probe_at_cap_is_not_a_refusal() {
        let mut parser = GrammarParser::new(nested_calls(4), call_ladder_grammar())
            .with_max_depth(20);
        let capped = parser.parse().expect("nested exactly to the cap must parse");
        assert!(!parser.depth_exceeded);
        let uncapped = GrammarParser::new(nested_calls(4), call_ladder_grammar())
            .parse()
            .expect("uncapped parse");
        assert_eq!(capped, uncapped, "capped and uncapped trees must be identical");

        // One level deeper is a genuine refusal: NAME can start `args`.
        let err = GrammarParser::new(nested_calls(5), call_ladder_grammar())
            .with_max_depth(20)
            .parse()
            .expect_err("one level past the cap must fail");
        assert!(err.is_depth_exceeded(), "{err}");
    }

    /// Tiny deterministic generator (SplitMix-style) so the differential test
    /// needs no dependency and is reproducible.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    fn random_element(rng: &mut Rng, rules: usize, size: usize) -> GrammarElement {
        let leaf = |rng: &mut Rng| match rng.below(7) {
            0 => lit("("),
            1 => lit(")"),
            2 => lit("a"),
            3 => lit(","),
            4 => tokref("NUMBER"),
            _ => rref(&format!("r{}", rng.below(rules))),
        };
        if size == 0 {
            return leaf(rng);
        }
        match rng.below(14) {
            0 | 1 => seq(
                (0..2 + rng.below(2)).map(|_| random_element(rng, rules, size - 1)).collect(),
            ),
            2 | 3 => alt(
                (0..2 + rng.below(2)).map(|_| random_element(rng, rules, size - 1)).collect(),
            ),
            4 => opt(random_element(rng, rules, size - 1)),
            5 => rep(random_element(rng, rules, size - 1)),
            6 => GrammarElement::NegativeLookahead {
                element: Box::new(random_element(rng, rules, size - 1)),
            },
            7 => GrammarElement::PositiveLookahead {
                element: Box::new(random_element(rng, rules, size - 1)),
            },
            8 => GrammarElement::Group { element: Box::new(random_element(rng, rules, size - 1)) },
            9 => GrammarElement::OneOrMore {
                element: Box::new(random_element(rng, rules, size - 1)),
            },
            10 | 11 => GrammarElement::SeparatedRepetition {
                // A frequently nullable element, so the separator can start
                // the whole construct.
                element: Box::new(opt(random_element(rng, rules, size - 1))),
                separator: Box::new(leaf(rng)),
                at_least_one: rng.below(2) == 0,
            },
            // A nullable-prefix reference: the shape of prefix cycles.
            12 => seq(vec![
                opt(rref(&format!("r{}", rng.below(rules)))),
                random_element(rng, rules, size - 1),
            ]),
            _ => leaf(rng),
        }
    }

    /// A rule body: mostly random, but biased towards the shapes that
    /// stress the at-cap pre-check: rule chains (so rules sit at the cap),
    /// separated repetitions over a nullable element (the separator can start
    /// the construct), and nullable-prefix references (prefix cycles).
    fn random_body(rng: &mut Rng, rules: usize) -> GrammarElement {
        let other = |rng: &mut Rng| rref(&format!("r{}", rng.below(rules)));
        match rng.below(8) {
            0 | 1 => random_element(rng, rules, 3),
            2 | 3 => other(rng),
            4 | 5 => seq(vec![
                GrammarElement::SeparatedRepetition {
                    element: Box::new(opt(match rng.below(3) {
                        0 => lit("a"),
                        1 => lit("("),
                        _ => other(rng),
                    })),
                    separator: Box::new(lit(",")),
                    at_least_one: rng.below(2) == 0,
                },
                opt(lit(")")),
            ]),
            6 => seq(vec![opt(other(rng)), other(rng), lit("a")]),
            _ => seq(vec![opt(other(rng)), random_element(rng, rules, 2)]),
        }
    }

    fn random_tokens(rng: &mut Rng) -> Vec<Token> {
        // A small random alphabet per input, so repeated-symbol inputs such as
        // `, , ,` or `( ( a` (the ones that fully match a rule) are common.
        let alphabet: Vec<usize> = (0..1 + rng.below(3)).map(|_| rng.below(5)).collect();
        let mut tokens = Vec::new();
        for _ in 0..rng.below(8) {
            tokens.push(match alphabet[rng.below(alphabet.len())] {
                0 => tok(TokenType::LParen, "("),
                1 => tok(TokenType::RParen, ")"),
                2 => tok(TokenType::Number, "0"),
                3 => tok(TokenType::Name, ","),
                _ => tok(TokenType::Name, "a"),
            });
        }
        tokens.push(tok(TokenType::Eof, ""));
        tokens
    }

    /// Differential property: for random small grammars and inputs, a capped
    /// parse is either the depth error or IDENTICAL to the uncapped parse in
    /// outcome (Ok with the same tree, or Err). Never Ok with a different
    /// tree, never an error where the uncapped parse succeeds.
    #[test]
    fn test_capped_parse_is_depth_error_or_identical_to_uncapped() {
        let mut depth_errors = 0usize;
        let mut compared_ok = 0usize;
        for seed in [0x00C0_FFEE_u64, 0xBAD_5EED, 0x1234_5678, 0xDEAD_BEEF, 7, 99] {
          let mut rng = Rng(seed);
          for _ in 0..300 {
            let rules = 2 + rng.below(3);
            // `start = ( r0 &EOF ) | soup`: the entry demands that r0 consume
            // everything, otherwise the lenient `soup` (which matches any
            // token soup) is the fallback. A pre-check that wrongly skips a
            // probe makes r0 fail where it should succeed, and the fallback
            // then yields a visibly DIFFERENT tree.
            let mut rule_list = vec![rule(
                "start",
                alt(vec![
                    seq(vec![
                        rref("r0"),
                        GrammarElement::PositiveLookahead { element: Box::new(tokref("EOF")) },
                    ]),
                    rref("soup"),
                ]),
            )];
            let mode = rng.below(4);
            if mode == 1 {
                // A rule chain ending in a separated repetition over a
                // nullable element: the separator can start the construct.
                let pick = |rng: &mut Rng| lit(["a", ",", "(", ")"][rng.below(4)]);
                let (elem, sep, tail) = (pick(&mut rng), pick(&mut rng), pick(&mut rng));
                let at_least_one = rng.below(2) == 0;
                rule_list.extend([
                    rule("r0", rref("r1")),
                    rule("r1", rref("r2")),
                    rule(
                        "r2",
                        seq(vec![
                            GrammarElement::SeparatedRepetition {
                                element: Box::new(opt(elem)),
                                separator: Box::new(sep),
                                at_least_one,
                            },
                            tail,
                        ]),
                    ),
                ]);
            } else if mode == 0 {
                // The prefix-cycle shape (q = [ c1 ] ... x = q) with random
                // literals: skipping any rule on or above the cycle changes
                // which memo entries the left-recursion cut leaves behind.
                let pick = |rng: &mut Rng| lit(["a", ",", "(", ")"][rng.below(4)]);
                let (z, w) = (pick(&mut rng), pick(&mut rng));
                rule_list.extend([
                    rule("r0", seq(vec![rref("r1"), rref("r6")])),
                    rule("r1", opt(rref("r2"))),
                    rule("r2", rref("r3")),
                    rule("r3", rref("r4")),
                    rule("r4", seq(vec![rref("r5"), z])),
                    rule("r5", rref("r1")),
                    rule("r6", alt(vec![seq(vec![rref("r5"), w]), rref("soup")])),
                ]);
            } else {
                rule_list.extend(
                    (0..rules).map(|i| rule(&format!("r{i}"), random_body(&mut rng, rules))),
                );
            }
            rule_list.push(rule(
                "soup",
                rep(alt(vec![
                    lit("("),
                    lit(")"),
                    lit("a"),
                    lit(","),
                    tokref("NUMBER"),
                ])),
            ));
            let grammar = ParserGrammar { rules: rule_list, version: 0 };
            for _ in 0..12 {
                let tokens = random_tokens(&mut rng);
                let uncapped = GrammarParser::new(tokens.clone(), grammar.clone()).parse();
                for cap in 1..9 {
                    let capped = GrammarParser::new(tokens.clone(), grammar.clone())
                        .with_max_depth(cap)
                        .parse();
                    match (&capped, &uncapped) {
                        (Err(e), _) if e.is_depth_exceeded() => depth_errors += 1,
                        (Ok(a), Ok(b)) => {
                            assert_eq!(a, b, "capped tree differs (cap {cap})");
                            compared_ok += 1;
                        }
                        (Err(_), Err(_)) => {}
                        (Ok(_), Err(e)) => {
                            panic!("capped Ok but uncapped Err ({e}) cap {cap} grammar {grammar:?} tokens {tokens:?}")
                        }
                        (Err(e), Ok(_)) => {
                            panic!("capped syntax error ({e}) but uncapped Ok, cap {cap} grammar {grammar:?} tokens {tokens:?}")
                        }
                    }
                }
            }
        }
        }
        assert!(depth_errors > 0 && compared_ok > 0, "generator too weak");
    }

    /// Parse `grammar_src` (EBNF) and check, at `cap`, that the capped parse
    /// is either the depth error or IDENTICAL to the uncapped parse.
    fn assert_capped_matches_uncapped_or_depth_error(grammar_src: &str, input: &[&str], cap: usize) {
        use grammar_tools::parser_grammar::parse_parser_grammar;
        let grammar = parse_parser_grammar(grammar_src).expect("grammar");
        let mut tokens: Vec<Token> =
            input.iter().map(|v| tok(TokenType::Name, v)).collect();
        tokens.push(tok(TokenType::Eof, ""));
        let uncapped = GrammarParser::new(tokens.clone(), grammar.clone())
            .parse()
            .expect("uncapped parse succeeds");
        match GrammarParser::new(tokens, grammar).with_max_depth(cap).parse() {
            Ok(capped) => assert_eq!(capped, uncapped, "capped parse diverged from uncapped"),
            Err(e) => assert!(e.is_depth_exceeded(), "unexpected syntax error: {e}"),
        }
    }

    /// Security review #1: `{ [ "n" ] // "," }+` can START with the separator,
    /// so FIRST(elems) must include `,`. Capped result must never be the
    /// lenient `start(b(...))` reading.
    #[test]
    fn test_first_of_separated_repetition_includes_separator_for_nullable_element() {
        assert_capped_matches_uncapped_or_depth_error(
            r#"
start = a | b ;
a = elems ;
elems = { [ "n" ] // "," }+ "end" ;
b = { "," | "n" | "end" } ;
"#,
            &[",", ",", "end"],
            2,
        );
    }

    /// Security review #2: skipping a rule's evaluation must not change which
    /// memo entries exist under the left-recursion cut (rules on or above a
    /// prefix cycle get no FIRST set).
    #[test]
    fn test_prefix_cycle_rules_are_never_skipped_at_the_cap() {
        let g = r#"
start = q tail ;
q = [ c1 ] ;
c1 = c2 ;
c2 = r ;
r = x "z" ;
x = q ;
tail = x "w" | soup ;
soup = { "w" | "a" | "z" } ;
"#;
        for cap in 1..8 {
            assert_capped_matches_uncapped_or_depth_error(g, &["w"], cap);
        }
    }

    /// Security review round 2: a rule that sits ABOVE a prefix cycle (it
    /// reaches the cycle without being on it) must not be skipped either.
    /// Narrowing the closure check to "on a cycle only" makes this fail.
    #[test]
    fn test_rule_above_prefix_cycle_is_never_skipped_at_the_cap() {
        let g = r#"
start = [ top ] tail ;
top = a1 ;
a1 = a2 ;
a2 = r ;
r = x "z" ;
x = [ y ] ;
y = x ;
tail = y "w" | soup ;
soup = { "w" | "a" | "z" } ;
"#;
        for cap in 1..9 {
            assert_capped_matches_uncapped_or_depth_error(g, &["w"], cap);
        }
    }
}

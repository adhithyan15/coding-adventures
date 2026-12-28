// compiler.go — Compiles Starlark AST to bytecode instructions.
//
// ════════════════════════════════════════════════════════════════════════
// OVERVIEW
// ════════════════════════════════════════════════════════════════════════
//
// This file is the heart of the Starlark compiler. It takes an Abstract
// Syntax Tree (AST) produced by the starlark-parser and emits a sequence
// of bytecode instructions that the virtual machine can execute.
//
// The compilation pipeline looks like this:
//
//	Source Code (string)
//	    │
//	    ▼
//	starlark-lexer: TokenizeStarlark(source)
//	    │
//	    ▼
//	starlark-parser: ParseStarlark(source)
//	    │
//	    ▼
//	AST (parser.ASTNode tree)
//	    │
//	    ▼
//	THIS FILE: compile AST to bytecode
//	    │
//	    ▼
//	CodeObject (instructions + constants + names)
//
// ════════════════════════════════════════════════════════════════════════
// HOW THE COMPILER WORKS
// ════════════════════════════════════════════════════════════════════════
//
// The compiler walks the AST recursively. For each node type (identified
// by its RuleName), it emits the appropriate bytecode instructions.
//
// For example, compiling "x = 1 + 2":
//
//  1. Visit assign_stmt node
//  2. Visit the RHS expression first (1 + 2)
//     a. Visit arith node
//     b. Visit left atom (1) -> emit LOAD_CONST 0  (adds 1 to constants)
//     c. Visit right atom (2) -> emit LOAD_CONST 1  (adds 2 to constants)
//     d. See "+" operator -> emit ADD
//  3. See "=" operator and LHS target "x"
//  4. Emit STORE_NAME 0  (adds "x" to names)
//
// Result: instructions=[LOAD_CONST 0, LOAD_CONST 1, ADD, STORE_NAME 0, HALT]
//
//	constants=[1, 2]
//	names=["x"]
//
// ════════════════════════════════════════════════════════════════════════
// AST STRUCTURE
// ════════════════════════════════════════════════════════════════════════
//
// The parser produces parser.ASTNode trees where:
//   - node.RuleName is the grammar rule name (e.g., "file", "assign_stmt")
//   - node.Children is []interface{} containing:
//   - *parser.ASTNode for nested grammar rules
//   - lexer.Token for terminal tokens (identifiers, literals, operators)
//
// Children are in source order. For "x = 1 + 2", assign_stmt's children are:
//
//	[expression_list("x"), Token("="), expression_list("1 + 2")]
//
// ════════════════════════════════════════════════════════════════════════
// NO SILENT OUTPUT
// ════════════════════════════════════════════════════════════════════════
//
// A compiler that skips what it does not understand produces a program that
// runs and gives the wrong answer. Every grammar rule is either translated in
// full or reported as a *SyntaxError.
//
// The work is split over four files:
//
//	compiler.go     state, the public API and the helpers for reading the tree
//	statements.go   statements and assignment targets
//	expressions.go  expressions, comprehensions, calls and functions
//	scope.go        which names are local, enclosing or global
package starlarkcompiler

import (
	"fmt"
	"math"
	"reflect"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
	starlarkparser "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-parser"
	vm "github.com/adhithyan15/coding-adventures/code/packages/go/virtual-machine"
)

// SyntaxError is a program the parser accepted but that has no meaning, or one
// this implementation does not support.
type SyntaxError struct {
	Msg          string
	Line, Column int
}

func (e *SyntaxError) Error() string {
	return fmt.Sprintf("%d:%d: %s", e.Line, e.Column, e.Msg)
}

// StarlarkCompiler holds the state of one code object being compiled: the
// module, or one function.
//
// Three parallel arrays make up the result:
//   - instructions: the bytecode program
//   - constants: literal values referenced by LOAD_CONST
//   - names: global and attribute names referenced by LOAD_NAME and friends
type StarlarkCompiler struct {
	instructions []vm.Instruction
	constants    []interface{}
	names        []string

	// scope says where each name lives (see scope.go).
	scope *scope
	// loops are the for loops around the statement being compiled.
	loops []*loop
	// blocks counts the if and for statements around it.
	blocks int
}

// loop remembers where continue goes and which break jumps need the exit.
type loop struct {
	start  int
	breaks []int
}

// NewStarlarkCompiler creates a compiler for a module.
func NewStarlarkCompiler() *StarlarkCompiler {
	result, _ := StartNew[*StarlarkCompiler]("starlark-ast-to-bytecode-compiler.NewStarlarkCompiler", nil,
		func(op *Operation[*StarlarkCompiler], rf *ResultFactory[*StarlarkCompiler]) *OperationResult[*StarlarkCompiler] {
			return rf.Generate(true, false, newCompiler(&scope{}))
		}).GetResult()
	return result
}

func newCompiler(s *scope) *StarlarkCompiler {
	return &StarlarkCompiler{
		instructions: []vm.Instruction{},
		constants:    []interface{}{},
		names:        []string{},
		scope:        s,
	}
}

func (c *StarlarkCompiler) code() vm.CodeObject {
	return vm.CodeObject{Instructions: c.instructions, Constants: c.constants, Names: c.names}
}

// ════════════════════════════════════════════════════════════════════════
// PUBLIC API
// ════════════════════════════════════════════════════════════════════════

// CompileStarlark is the one-shot entry point: source code in, CodeObject out.
//
//	code, err := CompileStarlark("x = 1 + 2\n")
//	// code.Instructions = [LOAD_CONST 0, LOAD_CONST 1, ADD, STORE_NAME 0, HALT]
//
// Lexing, parsing and compiling failures are all returned as errors.
func CompileStarlark(source string) (vm.CodeObject, error) {
	return CompileStarlarkWith(source, starlarkparser.ParseStarlark)
}

// CompileStarlarkWith is CompileStarlark with the parser supplied by the
// caller. An error from it is wrapped, so its type still says what it was.
func CompileStarlarkWith(source string, parse func(string) (*parser.ASTNode, error)) (vm.CodeObject, error) {
	return StartNew[vm.CodeObject]("starlark-ast-to-bytecode-compiler.CompileStarlark", vm.CodeObject{},
		func(op *Operation[vm.CodeObject], rf *ResultFactory[vm.CodeObject]) *OperationResult[vm.CodeObject] {
			op.AddProperty("sourceLen", len(source))
			ast, err := parse(source)
			if err != nil {
				return rf.Fail(vm.CodeObject{}, fmt.Errorf("parse error: %w", err))
			}
			code, err := compileModule(ast)
			if err != nil {
				return rf.Fail(vm.CodeObject{}, err)
			}
			return rf.Generate(true, false, code)
		}).GetResult()
}

// CompileAST compiles a pre-parsed AST. It panics with a *SyntaxError where
// CompileStarlark would return one.
func CompileAST(ast *parser.ASTNode) vm.CodeObject {
	result, _ := StartNew[vm.CodeObject]("starlark-ast-to-bytecode-compiler.CompileAST", vm.CodeObject{},
		func(op *Operation[vm.CodeObject], rf *ResultFactory[vm.CodeObject]) *OperationResult[vm.CodeObject] {
			code, err := compileModule(ast)
			if err != nil {
				panic(err)
			}
			return rf.Generate(true, false, code)
		}).PanicOnUnexpected().GetResult()
	return result
}

func compileModule(ast *parser.ASTNode) (code vm.CodeObject, err error) {
	defer func() {
		switch r := recover().(type) {
		case nil:
		case *SyntaxError:
			code, err = vm.CodeObject{}, r
		default:
			code, err = vm.CodeObject{}, fmt.Errorf("starlark compiler: %v", r)
		}
	}()
	if ast == nil || ast.RuleName != "file" {
		return vm.CodeObject{}, &SyntaxError{Msg: "not a Starlark file"}
	}
	c := newCompiler(&scope{})
	for _, statement := range extractNodes(ast) {
		c.compileStatement(statement)
	}
	c.emit(OpHalt)
	return c.code(), nil
}

// ════════════════════════════════════════════════════════════════════════
// EMITTING
// ════════════════════════════════════════════════════════════════════════

// emit appends a single instruction to the bytecode stream.
func (c *StarlarkCompiler) emit(opcode vm.OpCode, operand ...interface{}) {
	instr := vm.Instruction{Opcode: opcode}
	if len(operand) > 0 {
		instr.Operand = operand[0]
	}
	c.instructions = append(c.instructions, instr)
}

// addConstant adds a value to the constants pool and returns its index,
// reusing an equal comparable value. Maps (function descriptions) are not
// comparable and always get a fresh slot.
func (c *StarlarkCompiler) addConstant(value interface{}) int {
	if reflect.TypeOf(value) != nil && reflect.TypeOf(value).Comparable() {
		for i, v := range c.constants {
			if v == value {
				return i
			}
		}
	}
	c.constants = append(c.constants, value)
	return len(c.constants) - 1
}

func checkedIntLiteral(value int64, raw string) int {
	if value < math.MinInt || value > math.MaxInt {
		panic(fmt.Sprintf("integer literal out of range: %s", raw))
	}
	return int(value)
}

// addName adds a name to the names table and returns its index.
func (c *StarlarkCompiler) addName(name string) int {
	for i, n := range c.names {
		if n == name {
			return i
		}
	}
	c.names = append(c.names, name)
	return len(c.names) - 1
}

// currentOffset returns the index where the next instruction will be placed.
func (c *StarlarkCompiler) currentOffset() int {
	return len(c.instructions)
}

// emitJump emits a jump whose target is not yet known and returns its index.
func (c *StarlarkCompiler) emitJump(opcode vm.OpCode) int {
	idx := c.currentOffset()
	c.emit(opcode, 0)
	return idx
}

// patchJump points an earlier jump at the next instruction.
func (c *StarlarkCompiler) patchJump(jumpIdx int) {
	c.instructions[jumpIdx].Operand = c.currentOffset()
}

// ════════════════════════════════════════════════════════════════════════
// READING THE TREE
// ════════════════════════════════════════════════════════════════════════

// bad reports a program without meaning, at a node.
func bad(node *parser.ASTNode, format string, args ...interface{}) {
	panic(&SyntaxError{Msg: fmt.Sprintf(format, args...), Line: node.StartLine, Column: node.StartColumn})
}

// extractNodes returns all ASTNode children of a node.
func extractNodes(node *parser.ASTNode) []*parser.ASTNode {
	var nodes []*parser.ASTNode
	for _, child := range node.Children {
		if n, ok := child.(*parser.ASTNode); ok {
			nodes = append(nodes, n)
		}
	}
	return nodes
}

// extractTokens returns all token children of a node.
func extractTokens(node *parser.ASTNode) []lexer.Token {
	var tokens []lexer.Token
	for _, child := range node.Children {
		if t, ok := child.(lexer.Token); ok {
			tokens = append(tokens, t)
		}
	}
	return tokens
}

// firstToken is the text of a node's first own token, or "".
func firstToken(node *parser.ASTNode) string {
	for _, child := range node.Children {
		if t, ok := child.(lexer.Token); ok {
			return t.Value
		}
	}
	return ""
}

// words joins a node's own tokens, as in "not in".
func words(node *parser.ASTNode) string {
	var out []string
	for _, t := range extractTokens(node) {
		out = append(out, t.Value)
	}
	return strings.Join(out, " ")
}

// need returns the i'th ASTNode child, which the grammar guarantees.
func need(node *parser.ASTNode, i int) *parser.ASTNode {
	nodes := extractNodes(node)
	if i >= len(nodes) {
		bad(node, "unsupported syntax %q", node.RuleName)
	}
	return nodes[i]
}

// ════════════════════════════════════════════════════════════════════════
// OPERATORS
// ════════════════════════════════════════════════════════════════════════

var binaryOpMap = map[string]vm.OpCode{
	"+":  OpAdd,
	"-":  OpSub,
	"*":  OpMul,
	"/":  OpDiv,
	"//": OpFloorDiv,
	"%":  OpMod,
	"**": OpPower,
	"<<": OpLShift,
	">>": OpRShift,
	"&":  OpBitAnd,
	"|":  OpBitOr,
	"^":  OpBitXor,
}

var compareOpMap = map[string]vm.OpCode{
	"==":     OpCmpEq,
	"!=":     OpCmpNe,
	"<":      OpCmpLt,
	">":      OpCmpGt,
	"<=":     OpCmpLe,
	">=":     OpCmpGe,
	"in":     OpCmpIn,
	"not in": OpCmpNotIn,
}

// augmentedAssignOpMap maps augmented assignment operators (+=, -=, etc.)
// to their corresponding binary operation opcode.
var augmentedAssignOpMap = map[string]vm.OpCode{
	"+=":  OpAdd,
	"-=":  OpSub,
	"*=":  OpMul,
	"/=":  OpDiv,
	"//=": OpFloorDiv,
	"%=":  OpMod,
	"**=": OpPower,
	"<<=": OpLShift,
	">>=": OpRShift,
	"&=":  OpBitAnd,
	"|=":  OpBitOr,
	"^=":  OpBitXor,
}

// Disassemble returns a human-readable string representation of a CodeObject.
// Useful for debugging and testing.
func Disassemble(code vm.CodeObject) string {
	result, _ := StartNew[string]("starlark-ast-to-bytecode-compiler.Disassemble", "",
		func(op *Operation[string], rf *ResultFactory[string]) *OperationResult[string] {
			var sb strings.Builder
			for i, instr := range code.Instructions {
				name := OpcodeName[instr.Opcode]
				if name == "" {
					name = fmt.Sprintf("UNKNOWN(0x%02x)", int(instr.Opcode))
				}
				if instr.Operand != nil {
					fmt.Fprintf(&sb, "%04d  %-24s %v\n", i, name, instr.Operand)
				} else {
					fmt.Fprintf(&sb, "%04d  %s\n", i, name)
				}
			}
			return rf.Generate(true, false, sb.String())
		}).GetResult()
	return result
}

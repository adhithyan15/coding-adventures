// statements.go -- statements and the things that can be assigned to.
package starlarkcompiler

import (
	"strings"

	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
)

// compileStatement translates one statement. Grammar:
//
//	statement = compound_stmt | simple_stmt ;
//	simple_stmt = small_stmt { SEMICOLON small_stmt } NEWLINE ;
//	suite = simple_stmt | NEWLINE INDENT { statement } DEDENT ;
//
// Every statement leaves the stack as it found it.
func (c *StarlarkCompiler) compileStatement(node *parser.ASTNode) {
	switch node.RuleName {
	case "statement", "compound_stmt", "small_stmt":
		c.compileStatement(need(node, 0))
	case "simple_stmt", "suite":
		for _, child := range extractNodes(node) {
			c.compileStatement(child)
		}
	case "assign_stmt":
		c.compileAssign(node)
	case "return_stmt":
		if !c.scope.function {
			bad(node, "return outside a function")
		}
		if values := extractNodes(node); len(values) > 0 {
			c.compileExpr(values[0])
		} else {
			c.emit(OpLoadNone)
		}
		c.emit(OpReturnValue)
	case "break_stmt", "continue_stmt":
		if len(c.loops) == 0 {
			bad(node, "%s outside a loop", strings.TrimSuffix(node.RuleName, "_stmt"))
		}
		innermost := c.loops[len(c.loops)-1]
		if node.RuleName == "break_stmt" {
			// BREAK also discards the loop's iterator.
			innermost.breaks = append(innermost.breaks, c.emitJump(OpBreak))
		} else {
			c.emit(OpContinue, innermost.start)
		}
	case "pass_stmt":
	case "load_stmt":
		c.compileLoad(node)
	case "if_stmt":
		c.compileIf(node)
	case "for_stmt":
		c.compileFor(node)
	case "def_stmt":
		c.compileDef(node)
	default:
		bad(node, "unsupported syntax %q", node.RuleName)
	}
}

// compileIf translates if/elif/else. The children are (condition, suite) pairs
// with an optional final suite:
//
//	cond1; JUMP_IF_FALSE a; suite1; JUMP end
//	a: cond2; JUMP_IF_FALSE b; suite2; JUMP end
//	b: else-suite
//	end:
func (c *StarlarkCompiler) compileIf(node *parser.ASTNode) {
	nodes := extractNodes(node)
	c.blocks++
	var ends []int
	for len(nodes) >= 2 {
		c.compileExpr(nodes[0])
		next := c.emitJump(OpJumpIfFalse)
		c.compileStatement(nodes[1])
		nodes = nodes[2:]
		if len(nodes) > 0 {
			ends = append(ends, c.emitJump(OpJump))
		}
		c.patchJump(next)
	}
	for _, orElse := range nodes {
		c.compileStatement(orElse)
	}
	for _, jump := range ends {
		c.patchJump(jump)
	}
	c.blocks--
}

// compileFor translates a for loop:
//
//	iterable; GET_ITER
//	start: FOR_ITER end; store the loop variables; body; JUMP start
//	end:
func (c *StarlarkCompiler) compileFor(node *parser.ASTNode) {
	c.compileExpr(need(node, 1))
	c.emit(OpGetIter)
	current := &loop{start: c.currentOffset()}
	exit := c.emitJump(OpForIter)
	c.storeTarget(loopTarget(need(node, 0)))
	c.loops = append(c.loops, current)
	c.blocks++
	c.compileStatement(need(node, 2))
	c.blocks--
	c.loops = c.loops[:len(c.loops)-1]
	c.emit(OpJump, current.start)
	c.patchJump(exit)
	for _, jump := range current.breaks {
		c.patchJump(jump)
	}
}

// compileLoad translates load("module", "name", alias = "name"):
//
//	LOAD_MODULE; IMPORT_FROM name; STORE_NAME local; ... ; POP
func (c *StarlarkCompiler) compileLoad(node *parser.ASTNode) {
	if c.scope.function || c.blocks > 0 {
		bad(node, "load() is only allowed at top level")
	}
	module := ""
	for _, t := range extractTokens(node) {
		if t.TypeName == "STRING" {
			module = t.Value
			break
		}
	}
	c.emit(OpLoadModule, c.addConstant(module))
	arguments := extractNodes(node)
	if len(arguments) == 0 {
		bad(node, "load() names no symbols")
	}
	for _, argument := range arguments {
		tokens := extractTokens(argument)
		if len(tokens) == 0 {
			bad(argument, "unsupported load() argument")
		}
		remote := tokens[len(tokens)-1].Value
		local := remote
		if len(tokens) == 3 {
			local = tokens[0].Value
		}
		if strings.HasPrefix(remote, "_") || !isIdentifier(local) {
			bad(argument, "cannot load %q: not a public identifier", remote)
		}
		c.emit(OpImportFrom, c.addName(remote))
		c.emit(OpStoreName, c.addName(local))
	}
	c.emit(OpPop)
}

func isIdentifier(s string) bool {
	for i, r := range s {
		if !(r == '_' || r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || i > 0 && r >= '0' && r <= '9') {
			return false
		}
	}
	return s != ""
}

// ════════════════════════════════════════════════════════════════════════
// ASSIGNMENT
// ════════════════════════════════════════════════════════════════════════

// target is the left side of an assignment: exactly one of a name, an element
// (object[index]) or a list of targets to unpack into.
type target struct {
	name  string
	index *parser.ASTNode // the primary node ending in a [index] suffix
	elems []target
}

// parseTarget reads an expression as something assignable. The parser does not
// distinguish targets from values, so "f() = 1" arrives here and is refused.
func parseTarget(node *parser.ASTNode) target {
	// Skip the precedence levels that only pass one child through.
	// A list_body is kept: "[a] = v" unpacks, it is not "a = v".
	for len(node.Children) == 1 && node.RuleName != "list_body" {
		child, ok := node.Children[0].(*parser.ASTNode)
		if !ok {
			break
		}
		node = child
	}
	nodes := extractNodes(node)
	switch node.RuleName {
	case "atom":
		if tokens := extractTokens(node); len(tokens) == 1 && tokens[0].TypeName == "NAME" {
			return target{name: tokens[0].Value}
		}
	case "list_expr", "paren_expr":
		if len(nodes) == 0 {
			return target{elems: []target{}}
		}
		return parseTarget(nodes[0])
	case "expression_list", "list_body", "paren_body":
		if node.RuleName != "expression_list" || len(extractTokens(node)) > 0 {
			out := target{elems: []target{}}
			for _, child := range nodes {
				if child.RuleName == "comp_clause" {
					bad(node, "cannot assign to a comprehension")
				}
				out.elems = append(out.elems, parseTarget(child))
			}
			// "(x) = v" is a plain assignment; "[x] = v" and "x, = v" unpack.
			if node.RuleName == "paren_body" && len(extractTokens(node)) == 0 {
				return out.elems[0]
			}
			return out
		}
	case "primary":
		last := nodes[len(nodes)-1]
		if len(nodes) > 1 && firstToken(last) == "[" {
			if subscript := need(last, 0); len(extractTokens(subscript)) == 0 {
				return target{index: node}
			}
		}
	}
	bad(node, "cannot assign to this expression")
	return target{}
}

// loopTarget reads loop_vars = NAME { COMMA NAME }.
func loopTarget(node *parser.ASTNode) target {
	var names []target
	tokens := extractTokens(node)
	for _, t := range tokens {
		if t.TypeName == "NAME" {
			names = append(names, target{name: t.Value})
		}
	}
	if len(tokens) == 1 && len(names) == 1 {
		return names[0]
	}
	return target{elems: names}
}

// names lists the variables a target binds (elements bind none).
func (t target) names() []string {
	if t.name != "" {
		return []string{t.name}
	}
	var out []string
	for _, e := range t.elems {
		out = append(out, e.names()...)
	}
	return out
}

// storeTarget pops the value on top of the stack into t.
func (c *StarlarkCompiler) storeTarget(t target) {
	switch {
	case t.name != "":
		c.store(t.name)
	case t.index != nil:
		c.compileElement(t.index)
		c.emit(OpStoreSubscript)
	default:
		c.emit(OpUnpackSequence, len(t.elems))
		for _, e := range t.elems {
			c.storeTarget(e)
		}
	}
}

// compileElement pushes the object and the index of "object[index]".
func (c *StarlarkCompiler) compileElement(primary *parser.ASTNode) {
	nodes := extractNodes(primary)
	c.compilePrimary(primary, nodes[:len(nodes)-1])
	c.compileExpr(need(need(nodes[len(nodes)-1], 0), 0))
}

// compileAssign translates assign_stmt:
//
//	expression_list [ ( assign_op | augmented_assign_op ) expression_list ]
func (c *StarlarkCompiler) compileAssign(node *parser.ASTNode) {
	nodes := extractNodes(node)
	if len(nodes) == 1 {
		// An expression statement; its value is discarded.
		c.compileExpr(nodes[0])
		c.emit(OpPop)
		return
	}
	if len(nodes) != 3 {
		bad(node, "unsupported assignment")
	}
	operator := firstToken(nodes[1])
	left := parseTarget(nodes[0])
	if operator == "=" {
		c.compileExpr(nodes[2])
		c.storeTarget(left)
		return
	}
	opcode, ok := augmentedAssignOpMap[operator]
	switch {
	case !ok:
		bad(node, "unsupported operator %q", operator)
	case left.name != "":
		c.load(left.name)
		c.compileExpr(nodes[2])
		// The operand marks the in-place form: xs += ys extends xs itself.
		c.emit(opcode, true)
		c.store(left.name)
	case left.index != nil:
		// Object and index are evaluated once and kept in two hidden slots.
		if c.scope.temps == nil {
			c.scope.temps = []int{c.scope.newSlot("(object)"), c.scope.newSlot("(index)")}
		}
		object, index := c.scope.temps[0], c.scope.temps[1]
		c.compileElement(left.index)
		c.emit(OpStoreLocal, index)
		c.emit(OpStoreLocal, object)
		c.emit(OpLoadLocal, object)
		c.emit(OpLoadLocal, index)
		c.emit(OpLoadSubscript)
		c.compileExpr(nodes[2])
		c.emit(opcode, true)
		c.emit(OpLoadLocal, object)
		c.emit(OpLoadLocal, index)
		c.emit(OpStoreSubscript)
	default:
		bad(node, "cannot use %s with several targets", operator)
	}
}

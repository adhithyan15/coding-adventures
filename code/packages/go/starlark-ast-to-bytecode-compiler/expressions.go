// expressions.go -- expressions, comprehensions, calls and functions.
//
// Every expression leaves exactly one value on the stack.
package starlarkcompiler

import (
	"strconv"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
	vm "github.com/adhithyan15/coding-adventures/code/packages/go/virtual-machine"
)

// compileExpr translates any expression node.
func (c *StarlarkCompiler) compileExpr(node *parser.ASTNode) {
	nodes := extractNodes(node)
	switch node.RuleName {
	case "expression_list":
		if len(nodes) == 1 && len(extractTokens(node)) == 0 {
			c.compileExpr(nodes[0])
			return
		}
		c.compileAll(nodes)
		c.emit(OpBuildTuple, len(nodes))
	case "expression":
		// or_expr [ "if" or_expr "else" expression ]: the middle runs first.
		if len(nodes) == 3 {
			c.compileExpr(nodes[1])
			otherwise := c.emitJump(OpJumpIfFalse)
			c.compileExpr(nodes[0])
			end := c.emitJump(OpJump)
			c.patchJump(otherwise)
			c.compileExpr(nodes[2])
			c.patchJump(end)
			return
		}
		c.compileExpr(need(node, 0))
	case "lambda_expr":
		c.compileLambda(node)
	case "or_expr":
		c.compileShortCircuit(nodes, OpJumpIfTrueOrPop)
	case "and_expr":
		c.compileShortCircuit(nodes, OpJumpIfFalseOrPop)
	case "not_expr":
		c.compileExpr(need(node, 0))
		if firstToken(node) == "not" {
			c.emit(OpNot)
		}
	case "comparison":
		switch len(nodes) {
		case 1:
			c.compileExpr(nodes[0])
		case 3:
			opcode, ok := compareOpMap[words(nodes[1])]
			if !ok {
				bad(node, "unsupported comparison %q", words(nodes[1]))
			}
			c.compileExpr(nodes[0])
			c.compileExpr(nodes[2])
			c.emit(opcode)
		default:
			bad(node, "comparison operators do not chain; use parentheses or 'and'")
		}
	case "bitwise_or", "bitwise_xor", "bitwise_and", "shift", "arith", "term":
		c.compileChain(node)
	case "factor":
		c.compileExpr(need(node, 0))
		switch firstToken(node) {
		case "-":
			c.emit(OpNegate)
		case "+":
			// There is no unary-plus opcode: negating twice gives the number
			// back and refuses anything that is not one.
			c.emit(OpNegate)
			c.emit(OpNegate)
		case "~":
			c.emit(OpBitNot)
		}
	case "power":
		c.compileAll(nodes)
		if len(nodes) == 2 {
			c.emit(OpPower)
		}
	case "primary":
		c.compilePrimary(node, nodes)
	case "atom":
		c.compileAtom(node)
	case "list_expr":
		if len(nodes) == 0 {
			c.emit(OpBuildList, 0)
			return
		}
		c.compileListBody(nodes[0])
	case "dict_expr":
		if len(nodes) == 0 {
			c.emit(OpBuildDict, 0)
			return
		}
		c.compileDictBody(nodes[0])
	case "paren_expr":
		if len(nodes) == 0 {
			c.emit(OpBuildTuple, 0)
			return
		}
		c.compileParenBody(nodes[0])
	default:
		bad(node, "unsupported syntax %q", node.RuleName)
	}
}

func (c *StarlarkCompiler) compileAll(nodes []*parser.ASTNode) {
	for _, n := range nodes {
		c.compileExpr(n)
	}
}

// compileShortCircuit translates a chain of "or" (or "and"): evaluation stops
// at the first operand that decides the result, which is the value.
func (c *StarlarkCompiler) compileShortCircuit(nodes []*parser.ASTNode, opcode vm.OpCode) {
	var ends []int
	for i, n := range nodes {
		c.compileExpr(n)
		if i < len(nodes)-1 {
			ends = append(ends, c.emitJump(opcode))
		}
	}
	for _, jump := range ends {
		c.patchJump(jump)
	}
}

// compileChain translates a left-associative chain: operand {operator operand}.
func (c *StarlarkCompiler) compileChain(node *parser.ASTNode) {
	operator := ""
	for _, child := range node.Children {
		switch child := child.(type) {
		case lexer.Token:
			operator = child.Value
		case *parser.ASTNode:
			c.compileExpr(child)
			if operator != "" {
				opcode, ok := binaryOpMap[operator]
				if !ok {
					bad(node, "unsupported operator %q", operator)
				}
				c.emit(opcode)
				operator = ""
			}
		}
	}
}

// ════════════════════════════════════════════════════════════════════════
// PRIMARY: atom { .name | [subscript] | (arguments) }
// ════════════════════════════════════════════════════════════════════════

// compilePrimary translates the first of nodes, then each suffix after it.
func (c *StarlarkCompiler) compilePrimary(node *parser.ASTNode, nodes []*parser.ASTNode) {
	if len(nodes) == 0 {
		bad(node, "empty expression")
	}
	c.compileExpr(nodes[0])
	for _, suffix := range nodes[1:] {
		switch firstToken(suffix) {
		case ".":
			tokens := extractTokens(suffix)
			c.emit(OpLoadAttr, c.addName(tokens[len(tokens)-1].Value))
		case "[":
			c.compileSubscript(need(suffix, 0))
		case "(":
			c.compileCall(suffix)
		default:
			bad(suffix, "unsupported syntax %q", suffix.RuleName)
		}
	}
}

// compileSubscript translates x[i] or x[lo:hi:step], with x on the stack. For a
// slice, bit 0, 1 and 2 of the operand say that lo, hi and step were pushed.
func (c *StarlarkCompiler) compileSubscript(node *parser.ASTNode) {
	part, flags, slice := 0, 0, false
	for _, child := range node.Children {
		switch child := child.(type) {
		case lexer.Token:
			part, slice = part+1, true
		case *parser.ASTNode:
			if part > 2 {
				bad(node, "a slice has at most three parts")
			}
			c.compileExpr(child)
			flags |= 1 << part
		}
	}
	if slice {
		c.emit(OpLoadSlice, flags)
		return
	}
	c.emit(OpLoadSubscript)
}

// compileCall translates the arguments of a call. A call with only positional
// arguments is CALL_FUNCTION n; otherwise CALL_FUNCTION_KW lists, for each
// value pushed, how it was written: "", "*", "**" or the keyword's name.
//
//	argument = DOUBLE_STAR expression | STAR expression
//	         | NAME EQUALS expression | expression ;
func (c *StarlarkCompiler) compileCall(suffix *parser.ASTNode) {
	var shape []string
	plain := true
	named := map[string]bool{}
	lastStar := ""
	if list := extractNodes(suffix); len(list) > 0 {
		for _, argument := range extractNodes(list[0]) {
			kind := firstToken(argument) // "*", "**", the keyword's name or ""
			switch {
			case lastStar == "**":
				bad(argument, "no argument may follow **kwargs")
			case kind == "" && (len(named) > 0 || lastStar != ""):
				bad(argument, "positional argument follows a named or unpacked one")
			case named[kind]:
				bad(argument, "keyword argument %s given twice", kind)
			case kind == "*" || kind == "**":
				lastStar = kind
			case kind != "":
				named[kind] = true
			}
			plain = plain && kind == ""
			shape = append(shape, kind)
			c.compileExpr(need(argument, 0))
		}
	}
	if plain {
		c.emit(OpCallFunction, len(shape))
		return
	}
	c.emit(OpCallFunctionKW, shape)
}

// ════════════════════════════════════════════════════════════════════════
// ATOMS
// ════════════════════════════════════════════════════════════════════════

// compileAtom translates literals and names:
//
//	atom = INT | FLOAT | STRING { STRING } | NAME | "True" | "False" | "None"
//	     | list_expr | dict_expr | paren_expr ;
func (c *StarlarkCompiler) compileAtom(node *parser.ASTNode) {
	if nodes := extractNodes(node); len(nodes) == 1 {
		c.compileExpr(nodes[0])
		return
	}
	tokens := extractTokens(node)
	if len(tokens) == 0 {
		bad(node, "empty expression")
	}
	t := tokens[0]
	switch {
	case t.TypeName == "BYTES":
		bad(node, "bytes literals are unsupported")
	case t.TypeName == "STRING":
		var text strings.Builder
		for _, part := range tokens {
			text.WriteString(part.Value)
		}
		c.emit(OpLoadConst, c.addConstant(text.String()))
	case t.TypeName == "INT":
		if len(t.Value) > 1 && t.Value[0] == '0' && t.Value[1] >= '0' && t.Value[1] <= '9' {
			bad(node, "invalid integer %s: a leading zero needs the 0o prefix", t.Value)
		}
		v, err := strconv.ParseInt(t.Value, 0, 64)
		if err != nil {
			bad(node, "integer literal %s is out of range", t.Value)
		}
		c.emit(OpLoadConst, c.addConstant(checkedIntLiteral(v, t.Value)))
	case t.TypeName == "FLOAT":
		v, err := strconv.ParseFloat(t.Value, 64)
		if err != nil {
			bad(node, "float literal %s is out of range", t.Value)
		}
		c.emit(OpLoadConst, c.addConstant(v))
	case t.TypeName == "NAME":
		c.load(t.Value)
	case t.Value == "True":
		c.emit(OpLoadTrue)
	case t.Value == "False":
		c.emit(OpLoadFalse)
	case t.Value == "None":
		c.emit(OpLoadNone)
	default:
		bad(node, "unsupported literal %q", t.Value)
	}
}

func (c *StarlarkCompiler) compileListBody(body *parser.ASTNode) {
	nodes := extractNodes(body)
	if len(nodes) == 2 && nodes[1].RuleName == "comp_clause" {
		c.emit(OpBuildList, 0)
		c.compileComprehension(nodes[1], func(loops int) {
			c.compileExpr(nodes[0])
			c.emit(OpListAppend, loops)
		})
		return
	}
	c.compileAll(nodes)
	c.emit(OpBuildList, len(nodes))
}

// entry pushes the key and the value of dict_entry = expression COLON expression.
func (c *StarlarkCompiler) entry(node *parser.ASTNode) {
	c.compileExpr(need(node, 0))
	c.compileExpr(need(node, 1))
}

func (c *StarlarkCompiler) compileDictBody(body *parser.ASTNode) {
	nodes := extractNodes(body)
	if len(nodes) == 2 && nodes[1].RuleName == "comp_clause" {
		c.emit(OpBuildDict, 0)
		c.compileComprehension(nodes[1], func(loops int) {
			c.entry(nodes[0])
			c.emit(OpDictSet, loops)
		})
		return
	}
	for _, n := range nodes {
		c.entry(n)
	}
	c.emit(OpBuildDict, len(nodes))
}

func (c *StarlarkCompiler) compileParenBody(body *parser.ASTNode) {
	nodes := extractNodes(body)
	switch {
	case len(nodes) == 2 && nodes[1].RuleName == "comp_clause":
		bad(body, "generator expressions are not supported")
	case len(extractTokens(body)) > 0:
		c.compileAll(nodes)
		c.emit(OpBuildTuple, len(nodes))
	default:
		c.compileExpr(need(body, 0))
	}
}

// compileComprehension emits the nested loops of
//
//	comp_clause = comp_for { comp_for | comp_if } ;
//
// around inner, which adds one element. The collection being built sits under
// one iterator per loop, which is what inner's argument counts.
func (c *StarlarkCompiler) compileComprehension(node *parser.ASTNode, inner func(loops int)) {
	clauses := extractNodes(node)
	variables := map[string]int{}
	loops := 0
	for _, clause := range clauses {
		if clause.RuleName != "comp_for" {
			continue
		}
		loops++
		for _, name := range loopTarget(need(clause, 0)).names() {
			if _, ok := variables[name]; !ok {
				variables[name] = c.scope.newSlot(name)
			}
		}
	}
	// With several loops, a later one's variable exists but has no value yet
	// while an earlier iterable is evaluated. Clear what a previous run left.
	if loops > 1 {
		for _, slot := range variables {
			c.emit(OpLoadConst, c.addConstant(Unbound{}))
			c.emit(OpStoreLocal, slot)
		}
	}

	pushed := false
	var emit func(i, start int)
	emit = func(i, start int) {
		if i == len(clauses) {
			inner(loops)
			return
		}
		clause := clauses[i]
		if clause.RuleName == "comp_if" {
			c.compileExpr(need(clause, 0))
			// A false condition goes on to the next item.
			c.emit(OpJumpIfFalse, start)
			emit(i+1, start)
			return
		}
		// The first iterable is evaluated outside the comprehension's scope.
		c.compileExpr(need(clause, 1))
		if !pushed {
			c.scope.comprehensions = append(c.scope.comprehensions, variables)
			pushed = true
		}
		c.emit(OpGetIter)
		next := c.currentOffset()
		exit := c.emitJump(OpForIter)
		c.storeTarget(loopTarget(need(clause, 0)))
		emit(i+1, next)
		c.emit(OpJump, next)
		c.patchJump(exit)
	}
	emit(0, 0)
	c.scope.comprehensions = c.scope.comprehensions[:len(c.scope.comprehensions)-1]
}

// ════════════════════════════════════════════════════════════════════════
// FUNCTIONS
// ════════════════════════════════════════════════════════════════════════

// parameter is one entry of a def or lambda parameter list.
type parameter struct {
	name, star string
	value      *parser.ASTNode // the default, or nil
}

// parameters reads and checks a parameter list:
//
//	parameter = DOUBLE_STAR NAME | STAR NAME | NAME EQUALS expression | NAME ;
func parameters(list *parser.ASTNode) []parameter {
	var out []parameter
	seen := map[string]bool{}
	defaults, star, kwargs := false, false, false
	for _, node := range extractNodes(list) {
		var p parameter
		for _, t := range extractTokens(node) {
			switch {
			case t.Value == "*" || t.Value == "**":
				p.star = t.Value
			case t.TypeName == "NAME":
				p.name = t.Value
			}
		}
		if values := extractNodes(node); len(values) > 0 {
			p.value = values[0]
		}
		switch {
		case seen[p.name]:
			bad(node, "duplicate parameter %s", p.name)
		case kwargs:
			bad(node, "parameter %s follows **kwargs", p.name)
		case p.star == "**":
			kwargs = true
		case p.star == "*":
			if star {
				bad(node, "more than one *args parameter")
			}
			star = true
		case p.value != nil:
			defaults = true
		case defaults && !star:
			bad(node, "required parameter %s follows an optional one", p.name)
		}
		seen[p.name] = true
		out = append(out, p)
	}
	return out
}

// compileDef translates def name(parameters): suite.
func (c *StarlarkCompiler) compileDef(node *parser.ASTNode) {
	name := ""
	for _, t := range extractTokens(node) {
		if t.TypeName == "NAME" {
			name = t.Value
			break
		}
	}
	var list []parameter
	var suite *parser.ASTNode
	for _, child := range extractNodes(node) {
		switch child.RuleName {
		case "parameters":
			list = parameters(child)
		case "suite":
			suite = child
		}
	}
	if suite == nil {
		bad(node, "function %s has no body", name)
	}
	c.compileFunction(name, list, suite, func(body *StarlarkCompiler) {
		body.compileStatement(suite)
		body.emit(OpLoadNone)
		body.emit(OpReturnValue)
	})
	c.store(name)
}

// compileLambda translates lambda parameters: expression.
func (c *StarlarkCompiler) compileLambda(node *parser.ASTNode) {
	var list []parameter
	var expression *parser.ASTNode
	for _, child := range extractNodes(node) {
		if child.RuleName == "lambda_params" {
			list = parameters(child)
		} else {
			expression = child
		}
	}
	if expression == nil {
		bad(node, "lambda has no body")
	}
	c.compileFunction("lambda", list, nil, func(body *StarlarkCompiler) {
		body.compileExpr(expression)
		body.emit(OpReturnValue)
	})
}

// compileFunction leaves a new function on the stack. Default values are
// evaluated here, in the enclosing scope, when the def statement runs.
func (c *StarlarkCompiler) compileFunction(name string, list []parameter, suite *parser.ASTNode, emit func(*StarlarkCompiler)) {
	inner := &scope{function: true, parent: c.scope}
	params, stars, hasDefault := []string{}, []string{}, []bool{}
	defaults := 0
	for _, p := range list {
		inner.declare(p.name)
		params = append(params, p.name)
		stars = append(stars, p.star)
		hasDefault = append(hasDefault, p.value != nil)
		if p.value != nil {
			c.compileExpr(p.value)
			defaults++
		}
	}
	if suite != nil {
		for _, local := range assignedNames(suite, nil) {
			inner.declare(local)
		}
	}
	body := newCompiler(inner)
	emit(body)
	c.emit(OpMakeFunction, c.addConstant(map[string]interface{}{
		"name":          name,
		"code":          body.code(),
		"params":        params,
		"stars":         stars,
		"has_default":   hasDefault,
		"default_count": defaults,
		"locals":        inner.slots,
	}))
}

// assignedNames collects, in order of appearance, every name a suite binds. A
// nested def binds its own name; what its body binds belongs to it.
func assignedNames(node *parser.ASTNode, into []string) []string {
	switch node.RuleName {
	case "assign_stmt":
		if nodes := extractNodes(node); len(nodes) == 3 {
			into = append(into, parseTarget(nodes[0]).names()...)
		}
		return into
	case "for_stmt":
		into = append(into, loopTarget(need(node, 0)).names()...)
	case "def_stmt":
		for _, t := range extractTokens(node) {
			if t.TypeName == "NAME" {
				return append(into, t.Value)
			}
		}
		return into
	case "expression", "expression_list", "loop_vars":
		return into
	}
	for _, child := range extractNodes(node) {
		into = assignedNames(child, into)
	}
	return into
}

package nibircompiler

import (
	"fmt"
	"strconv"

	ir "github.com/adhithyan15/coding-adventures/code/packages/go/compiler-ir"
	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
	nibtypechecker "github.com/adhithyan15/coding-adventures/code/packages/go/nib-type-checker"
	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
)

const (
	regZero                  = 0
	regScratch               = 1
	regArgBase               = 2
	defaultLocalRegisterBase = 8
)

type CompileResult struct {
	Program *ir.IrProgram
}

type Compiler struct {
	config        BuildConfig
	typedAST      *nibtypechecker.TypedAST
	idGen         *ir.IDGenerator
	program       *ir.IrProgram
	loopCount     int
	ifCount       int
	registerFloor int
	constValues   map[string]int
	// liveTemps holds registers that carry a spilled left operand (see protectLeft).
	liveTemps []int
}

// compileError is the panic payload used to abort compilation with a message.
type compileError struct{ message string }

func (e compileError) Error() string { return e.message }

// fail aborts compilation: an unsupported construct must be an error, never a
// silent default (returning the left operand, loading 0, ...).
func fail(format string, args ...any) {
	panic(compileError{message: "nib-ir-compiler: " + fmt.Sprintf(format, args...)})
}

// CompileNib compiles a typed Nib AST.  It panics with a descriptive error if
// the program uses a construct that cannot be compiled correctly (saturating
// add, an unresolvable name, ...); use CompileNibChecked to receive that as an
// error value instead.
func CompileNib(typedAST *nibtypechecker.TypedAST, config BuildConfig) CompileResult {
	result, err := CompileNibChecked(typedAST, config)
	if err != nil {
		panic(err)
	}
	return result
}

// CompileNibChecked is CompileNib with unsupported constructs reported as an
// error instead of a panic.
func CompileNibChecked(typedAST *nibtypechecker.TypedAST, config BuildConfig) (result CompileResult, err error) {
	defer func() {
		if recovered := recover(); recovered != nil {
			if ce, ok := recovered.(compileError); ok {
				result, err = CompileResult{}, ce
				return
			}
			panic(recovered)
		}
	}()
	compiler := &Compiler{
		config:      config,
		typedAST:    typedAST,
		idGen:       ir.NewIDGenerator(),
		program:     ir.NewIrProgram("_start"),
		constValues: map[string]int{},
	}
	compiler.compile(typedAST.Root)
	return CompileResult{Program: compiler.program}, nil
}

func (c *Compiler) compile(ast *parser.ASTNode) {
	for _, child := range childNodes(ast) {
		inner := unwrapTopDecl(child)
		if inner == nil {
			continue
		}
		if inner.RuleName == "const_decl" {
			info := c.extractDeclInfo(inner)
			if info.name != "" {
				c.constValues[info.name] = info.initValue
			}
		} else if inner.RuleName == "static_decl" {
			c.emitStaticData(inner)
		}
	}
	c.emitEntryPoint(ast)
	for _, child := range childNodes(ast) {
		if inner := unwrapTopDecl(child); inner != nil && inner.RuleName == "fn_decl" {
			c.compileFunction(inner)
		}
	}
}

func (c *Compiler) emit(opcode ir.IrOp, operands ...ir.IrOperand) int {
	id := c.idGen.Next()
	c.program.AddInstruction(ir.IrInstruction{Opcode: opcode, Operands: operands, ID: id})
	return id
}

func (c *Compiler) emitLabel(name string) {
	c.program.AddInstruction(ir.IrInstruction{Opcode: ir.OpLabel, Operands: []ir.IrOperand{ir.IrLabel{Name: name}}, ID: -1})
}

func (c *Compiler) emitComment(text string) {
	if c.config.InsertDebugComments {
		c.program.AddInstruction(ir.IrInstruction{Opcode: ir.OpComment, Operands: []ir.IrOperand{ir.IrLabel{Name: text}}, ID: -1})
	}
}

type declInfo struct {
	name      string
	nibType   nibtypechecker.NibType
	hasType   bool
	initValue int
}

func (c *Compiler) extractDeclInfo(node *parser.ASTNode) declInfo {
	info := declInfo{}
	for _, child := range node.Children {
		switch value := child.(type) {
		case *parser.ASTNode:
			if value.RuleName == "type" && !info.hasType {
				if parsed, ok := resolveTypeNode(value); ok {
					info.nibType = parsed
					info.hasType = true
				}
			} else if isExpressionNode(value) {
				info.initValue = extractConstInt(value)
			}
		case lexer.Token:
			if info.name == "" && tokenTypeName(value) == "NAME" {
				info.name = value.Value
			}
			if tokenTypeName(value) == "INT_LIT" || tokenTypeName(value) == "HEX_LIT" {
				if parsed, ok := parseLiteral(value.Value, tokenTypeName(value)); ok {
					info.initValue = parsed
				}
			}
		}
	}
	return info
}

func (c *Compiler) emitStaticData(node *parser.ASTNode) {
	info := c.extractDeclInfo(node)
	if info.name == "" || !info.hasType {
		return
	}
	c.emitComment("static " + info.name + ": " + string(info.nibType))
	c.program.AddData(ir.IrDataDecl{Label: info.name, Size: typeSizeBytes(info.nibType), Init: info.initValue})
}

func (c *Compiler) emitEntryPoint(ast *parser.ASTNode) {
	c.emitLabel("_start")
	c.emitComment("program entry point: initialize v0=0, call main, halt")
	c.emit(ir.OpLoadImm, ir.IrRegister{Index: regZero}, ir.IrImmediate{Value: 0})
	if hasFunctionNamed(ast, "main") {
		c.emit(ir.OpCall, ir.IrLabel{Name: "_fn_main"})
	}
	c.emit(ir.OpHalt)
}

func (c *Compiler) compileFunction(node *parser.ASTNode) {
	functionName := ""
	var blockNode *parser.ASTNode
	params := extractParams(node)
	for _, child := range node.Children {
		switch value := child.(type) {
		case *parser.ASTNode:
			if value.RuleName == "block" {
				blockNode = value
			}
		case lexer.Token:
			if functionName == "" && tokenTypeName(value) == "NAME" {
				functionName = value.Value
			}
		}
	}
	if functionName == "" || blockNode == nil {
		return
	}
	c.emitComment("function: " + functionName)
	c.emitLabel("_fn_" + functionName)
	registers := map[string]int{}
	nextRegister := regArgBase
	if c.config.CopyParametersToLocals {
		nextRegister = c.firstLocalRegister(len(params))
		for index, param := range params {
			argRegister := regArgBase + index
			registers[param[0]] = nextRegister
			c.emit(ir.OpAddImm, ir.IrRegister{Index: nextRegister}, ir.IrRegister{Index: argRegister}, ir.IrImmediate{Value: 0})
			nextRegister++
		}
	} else {
		for _, param := range params {
			registers[param[0]] = nextRegister
			nextRegister++
		}
	}
	c.registerFloor = nextRegister
	c.compileBlock(blockNode, registers, nextRegister)
	c.emit(ir.OpRet)
	c.registerFloor = 0
}

func (c *Compiler) localRegisterBase() int {
	if c.config.LocalRegisterBase > 0 {
		return c.config.LocalRegisterBase
	}
	return defaultLocalRegisterBase
}

func (c *Compiler) firstLocalRegister(paramCount int) int {
	base := c.localRegisterBase()
	argLimit := regArgBase + paramCount
	if base < argLimit {
		return argLimit
	}
	return base
}

func (c *Compiler) nextAvailableRegister(nextRegister int) int {
	if nextRegister < c.registerFloor {
		return c.registerFloor
	}
	return nextRegister
}

func (c *Compiler) claimRegisterBlock(nextRegister int, count int) int {
	base := c.nextAvailableRegister(nextRegister)
	if count > 0 && base+count > c.registerFloor {
		c.registerFloor = base + count
	}
	return base
}

func (c *Compiler) compileBlock(block *parser.ASTNode, registers map[string]int, nextRegister int) int {
	current := c.nextAvailableRegister(nextRegister)
	for _, child := range childNodes(block) {
		if child.RuleName == "stmt" && len(child.Children) > 0 {
			if inner, ok := child.Children[0].(*parser.ASTNode); ok {
				current = c.compileStatement(inner, registers, current)
			}
		}
	}
	return current
}

func (c *Compiler) compileStatement(node *parser.ASTNode, registers map[string]int, nextRegister int) int {
	switch node.RuleName {
	case "let_stmt":
		return c.compileLet(node, registers, nextRegister)
	case "assign_stmt":
		c.compileAssign(node, registers)
	case "return_stmt":
		c.compileReturn(node, registers)
	case "for_stmt":
		return c.compileFor(node, registers, nextRegister)
	case "if_stmt":
		c.compileIf(node, registers, nextRegister)
	case "expr_stmt":
		if exprs := expressionChildren(node); len(exprs) > 0 {
			c.compileExpr(exprs[0], registers)
		}
	}
	return nextRegister
}

func (c *Compiler) compileLet(node *parser.ASTNode, registers map[string]int, nextRegister int) int {
	name := ""
	var typeNode *parser.ASTNode
	var expression *parser.ASTNode
	for _, child := range node.Children {
		switch value := child.(type) {
		case *parser.ASTNode:
			if value.RuleName == "type" {
				typeNode = value
			} else if isExpressionNode(value) {
				expression = value
			}
		case lexer.Token:
			if name == "" && tokenTypeName(value) == "NAME" {
				name = value.Value
			}
		}
	}
	if name == "" || expression == nil {
		return nextRegister
	}
	destination := c.claimRegisterBlock(nextRegister, 1)
	registers[name] = destination
	resultRegister := c.compileExpr(expression, registers)
	if resultRegister != destination {
		c.emit(ir.OpAddImm, ir.IrRegister{Index: destination}, ir.IrRegister{Index: resultRegister}, ir.IrImmediate{Value: 0})
	}
	if typeNode != nil {
		if nibType, ok := resolveTypeNode(typeNode); ok {
			c.emitComment("let " + name + ": " + string(nibType))
		}
	}
	return destination + 1
}

func (c *Compiler) compileAssign(node *parser.ASTNode, registers map[string]int) {
	name := ""
	var expression *parser.ASTNode
	for _, child := range node.Children {
		switch value := child.(type) {
		case *parser.ASTNode:
			if isExpressionNode(value) {
				expression = value
			}
		case lexer.Token:
			if name == "" && tokenTypeName(value) == "NAME" {
				name = value.Value
			}
		}
	}
	target, ok := registers[name]
	if !ok || expression == nil {
		return
	}
	valueRegister := c.compileExpr(expression, registers)
	c.emit(ir.OpAddImm, ir.IrRegister{Index: target}, ir.IrRegister{Index: valueRegister}, ir.IrImmediate{Value: 0})
}

func (c *Compiler) compileReturn(node *parser.ASTNode, registers map[string]int) {
	if exprs := expressionChildren(node); len(exprs) > 0 {
		valueRegister := c.compileExpr(exprs[0], registers)
		if valueRegister != regScratch {
			c.emit(ir.OpAddImm, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: valueRegister}, ir.IrImmediate{Value: 0})
		}
	}
	c.emit(ir.OpRet)
}

func (c *Compiler) compileFor(node *parser.ASTNode, registers map[string]int, nextRegister int) int {
	loopVar := ""
	var blockNode *parser.ASTNode
	exprs := expressionChildren(node)
	for _, child := range node.Children {
		switch value := child.(type) {
		case *parser.ASTNode:
			if value.RuleName == "block" {
				blockNode = value
			}
		case lexer.Token:
			if loopVar == "" && tokenTypeName(value) == "NAME" {
				loopVar = value.Value
			}
		}
	}
	if loopVar == "" || len(exprs) < 2 || blockNode == nil {
		return nextRegister
	}
	baseRegister := c.claimRegisterBlock(nextRegister, 2)
	loopRegister := baseRegister
	limitRegister := baseRegister + 1
	startLabel := "loop_" + strconv.Itoa(c.loopCount) + "_start"
	endLabel := "loop_" + strconv.Itoa(c.loopCount) + "_end"
	c.loopCount++

	registers[loopVar] = loopRegister
	startValueRegister := c.compileExpr(exprs[0], registers)
	if startValueRegister != loopRegister {
		c.emit(ir.OpAddImm, ir.IrRegister{Index: loopRegister}, ir.IrRegister{Index: startValueRegister}, ir.IrImmediate{Value: 0})
	}
	limitValueRegister := c.compileExpr(exprs[1], registers)
	if limitValueRegister != limitRegister {
		c.emit(ir.OpAddImm, ir.IrRegister{Index: limitRegister}, ir.IrRegister{Index: limitValueRegister}, ir.IrImmediate{Value: 0})
	}

	c.emitLabel(startLabel)
	c.emit(ir.OpCmpLt, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: loopRegister}, ir.IrRegister{Index: limitRegister})
	c.emit(ir.OpBranchZ, ir.IrRegister{Index: regScratch}, ir.IrLabel{Name: endLabel})

	nested := copyRegisters(registers)
	c.compileBlock(blockNode, nested, baseRegister+2)
	c.emit(ir.OpAddImm, ir.IrRegister{Index: loopRegister}, ir.IrRegister{Index: loopRegister}, ir.IrImmediate{Value: 1})
	c.emit(ir.OpJump, ir.IrLabel{Name: startLabel})
	c.emitLabel(endLabel)
	return baseRegister + 2
}

func (c *Compiler) compileIf(node *parser.ASTNode, registers map[string]int, nextRegister int) {
	exprs := expressionChildren(node)
	if len(exprs) == 0 {
		return
	}
	conditionRegister := c.compileExpr(exprs[0], registers)
	elseLabel := "if_" + strconv.Itoa(c.ifCount) + "_else"
	endLabel := "if_" + strconv.Itoa(c.ifCount) + "_end"
	c.ifCount++
	c.emit(ir.OpBranchZ, ir.IrRegister{Index: conditionRegister}, ir.IrLabel{Name: elseLabel})

	blocks := []*parser.ASTNode{}
	for _, child := range childNodes(node) {
		if child.RuleName == "block" {
			blocks = append(blocks, child)
		}
	}
	if len(blocks) > 0 {
		c.compileBlock(blocks[0], copyRegisters(registers), nextRegister)
	}
	c.emit(ir.OpJump, ir.IrLabel{Name: endLabel})
	c.emitLabel(elseLabel)
	if len(blocks) > 1 {
		c.compileBlock(blocks[1], copyRegisters(registers), nextRegister)
	}
	c.emitLabel(endLabel)
}

func (c *Compiler) compileExpr(node any, registers map[string]int) int {
	switch value := node.(type) {
	case lexer.Token:
		return c.compileTokenExpr(value, registers)
	case *parser.ASTNode:
		switch value.RuleName {
		case "call_expr":
			return c.compileCallExpr(value, registers)
		case "primary":
			return c.compilePrimary(value, registers)
		case "add_expr":
			return c.compileAddExpr(value, registers)
		case "or_expr", "and_expr", "eq_expr", "cmp_expr", "bitwise_expr", "unary_expr", "expr":
			return c.compileCompoundExpr(value, registers)
		default:
			if len(value.Children) == 1 {
				return c.compileExpr(value.Children[0], registers)
			}
		}
	}
	return regScratch
}

func (c *Compiler) compileTokenExpr(token lexer.Token, registers map[string]int) int {
	typeName := tokenTypeName(token)
	if typeName == "INT_LIT" || typeName == "HEX_LIT" {
		parsed, ok := parseLiteral(token.Value, typeName)
		if !ok {
			fail("literal %q does not fit", token.Value)
		}
		c.emit(ir.OpLoadImm, ir.IrRegister{Index: regScratch}, ir.IrImmediate{Value: parsed})
		return regScratch
	}
	if token.Value == "true" || token.Value == "false" {
		value := 0
		if token.Value == "true" {
			value = 1
		}
		c.emit(ir.OpLoadImm, ir.IrRegister{Index: regScratch}, ir.IrImmediate{Value: value})
		return regScratch
	}
	if registerIndex, ok := registers[token.Value]; ok {
		return registerIndex
	}
	if value, ok := c.constValues[token.Value]; ok {
		c.emit(ir.OpLoadImm, ir.IrRegister{Index: regScratch}, ir.IrImmediate{Value: value})
		return regScratch
	}
	// Fail closed: loading nothing for a name we cannot resolve would give the
	// program a wrong value without any diagnostic.
	fail("cannot resolve name %q (static variable reads are not implemented)", token.Value)
	return regScratch
}

func (c *Compiler) compilePrimary(node *parser.ASTNode, registers map[string]int) int {
	if len(node.Children) == 0 {
		return regScratch
	}
	// Parenthesized: "(" expr ")".  Must be tested before the generic case,
	// which would compile the LPAREN token as a leaf and silently drop the
	// whole inner expression.
	if token, ok := node.Children[0].(lexer.Token); ok && tokenTypeName(token) == "LPAREN" && len(node.Children) >= 2 {
		return c.compileExpr(node.Children[1], registers)
	}
	return c.compileExpr(node.Children[0], registers)
}

func (c *Compiler) compileCallExpr(node *parser.ASTNode, registers map[string]int) int {
	functionName := ""
	args := []*parser.ASTNode{}
	for _, child := range node.Children {
		switch value := child.(type) {
		case *parser.ASTNode:
			if value.RuleName == "arg_list" {
				args = append(args, expressionChildren(value)...)
			}
		case lexer.Token:
			if functionName == "" && tokenTypeName(value) == "NAME" {
				functionName = value.Value
			}
		}
	}
	if functionName == "" {
		return regScratch
	}
	// A spilled left operand lives in a register the callee may reuse: copy
	// each live temporary aside before the call and restore it afterwards.
	type savedTemp struct{ original, copy int }
	saved := []savedTemp{}
	nextSave := c.firstFreeTemp()
	for _, temp := range c.liveTemps {
		c.emit(ir.OpAddImm, ir.IrRegister{Index: nextSave}, ir.IrRegister{Index: temp}, ir.IrImmediate{Value: 0})
		saved = append(saved, savedTemp{original: temp, copy: nextSave})
		nextSave++
	}
	liveBefore := len(c.liveTemps)
	for _, s := range saved {
		c.liveTemps = append(c.liveTemps, s.copy)
	}
	stagedArgBase := c.claimRegisterBlock(max(regArgBase+len(args), c.firstFreeTemp()), len(args))
	for index, arg := range args {
		valueRegister := c.compileExpr(arg, registers)
		destination := stagedArgBase + index
		if valueRegister != destination {
			c.emit(ir.OpAddImm, ir.IrRegister{Index: destination}, ir.IrRegister{Index: valueRegister}, ir.IrImmediate{Value: 0})
		}
	}
	for index := range args {
		source := stagedArgBase + index
		destination := regArgBase + index
		if source != destination {
			c.emit(ir.OpAddImm, ir.IrRegister{Index: destination}, ir.IrRegister{Index: source}, ir.IrImmediate{Value: 0})
		}
	}
	c.emit(ir.OpCall, ir.IrLabel{Name: "_fn_" + functionName})
	c.liveTemps = c.liveTemps[:liveBefore]
	for _, s := range saved {
		c.emit(ir.OpAddImm, ir.IrRegister{Index: s.original}, ir.IrRegister{Index: s.copy}, ir.IrImmediate{Value: 0})
	}
	return regScratch
}

func (c *Compiler) compileCompoundExpr(node *parser.ASTNode, registers map[string]int) int {
	if len(node.Children) == 1 {
		return c.compileExpr(node.Children[0], registers)
	}
	if node.RuleName == "unary_expr" && len(node.Children) >= 2 {
		if operator, ok := node.Children[0].(lexer.Token); ok && (operator.Value == "!" || operator.Value == "~") {
			operandRegister := c.compileExpr(node.Children[1], registers)
			return c.emitUnary(operator.Value, operandRegister, node)
		}
	}
	leftRegister := c.compileExpr(node.Children[0], registers)
	for index := 1; index < len(node.Children)-1; index += 2 {
		operatorToken, ok := node.Children[index].(lexer.Token)
		if !ok {
			fail("operator in %s is not a token", node.RuleName)
		}
		operand, spilled := c.protectLeft(leftRegister, node.Children[index+1], registers)
		rightRegister := c.compileExpr(node.Children[index+1], registers)
		result := c.emitBinary(operatorToken.Value, operand, rightRegister)
		c.releaseLeft(spilled)
		leftRegister = result
	}
	return leftRegister
}

func (c *Compiler) compileAddExpr(node *parser.ASTNode, registers map[string]int) int {
	if len(node.Children) == 1 {
		return c.compileExpr(node.Children[0], registers)
	}
	leftRegister := c.compileExpr(node.Children[0], registers)
	for index := 1; index < len(node.Children)-1; index += 2 {
		operatorToken, ok := node.Children[index].(lexer.Token)
		if !ok {
			fail("operator in %s is not a token", node.RuleName)
		}
		operand, spilled := c.protectLeft(leftRegister, node.Children[index+1], registers)
		rightRegister := c.compileExpr(node.Children[index+1], registers)
		nibType, _ := c.typedAST.TypeOf(node)
		result := c.emitAddOp(operatorToken.Value, operand, rightRegister, nibType)
		c.releaseLeft(spilled)
		leftRegister = result
	}
	return leftRegister
}

// Expression temporaries.
//
// Every literal, call result and operator result lands in scratch v1. That is
// fine for `a +% b` (variables have their own registers) but wrong when BOTH
// operands are scratch-resident: `2 +% 3` loaded 2 then 3 into v1 and computed
// 3 + 3. The same clobbering hit `(a +% 1) +% 2` and `~(a +% 1)`. If the left
// result is in v1 and the right operand is anything but a plain variable, copy
// the left value to a temporary above the variable registers first; the
// temporary is released once the operator has been emitted.

// firstFreeTemp is the lowest register not owned by a variable or live temp.
func (c *Compiler) firstFreeTemp() int {
	free := c.registerFloor
	for _, temp := range c.liveTemps {
		if temp+1 > free {
			free = temp + 1
		}
	}
	return free
}

func (c *Compiler) isPlainVariable(node any, registers map[string]int) bool {
	for {
		ast, ok := node.(*parser.ASTNode)
		if !ok {
			break
		}
		if len(ast.Children) != 1 {
			return false
		}
		node = ast.Children[0]
	}
	token, ok := node.(lexer.Token)
	if !ok || tokenTypeName(token) != "NAME" || token.Value == "true" || token.Value == "false" {
		return false
	}
	_, isVar := registers[token.Value]
	_, isConst := c.constValues[token.Value]
	return isVar && !isConst
}

func (c *Compiler) protectLeft(left int, rightNode any, registers map[string]int) (int, bool) {
	if left != regScratch || c.isPlainVariable(rightNode, registers) {
		return left, false
	}
	temp := c.firstFreeTemp()
	c.emit(ir.OpAddImm, ir.IrRegister{Index: temp}, ir.IrRegister{Index: left}, ir.IrImmediate{Value: 0})
	c.liveTemps = append(c.liveTemps, temp)
	return temp, true
}

func (c *Compiler) releaseLeft(spilled bool) {
	if spilled {
		c.liveTemps = c.liveTemps[:len(c.liveTemps)-1]
	}
}

func (c *Compiler) emitUnary(operator string, operandRegister int, node *parser.ASTNode) int {
	if operator == "!" {
		c.emit(ir.OpCmpEq, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: operandRegister}, ir.IrRegister{Index: regZero})
		return regScratch
	}
	if operator != "~" {
		fail("unsupported unary operator %q", operator)
	}
	nibType, _ := c.typedAST.TypeOf(node)
	mask := 0x0F
	if nibType == nibtypechecker.TypeU8 {
		mask = 0xFF
	}
	// Load the mask into a TEMPORARY, not v1: the operand itself may be sitting
	// in v1 (e.g. `~(a +% 1)`).
	maskRegister := c.firstFreeTemp()
	c.emit(ir.OpLoadImm, ir.IrRegister{Index: maskRegister}, ir.IrImmediate{Value: mask})
	c.emit(ir.OpSub, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: maskRegister}, ir.IrRegister{Index: operandRegister})
	return regScratch
}

func (c *Compiler) emitBinary(operator string, leftRegister int, rightRegister int) int {
	switch operator {
	case "==":
		c.emit(ir.OpCmpEq, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: leftRegister}, ir.IrRegister{Index: rightRegister})
		return regScratch
	case "!=":
		c.emit(ir.OpCmpNe, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: leftRegister}, ir.IrRegister{Index: rightRegister})
		return regScratch
	case "<":
		c.emit(ir.OpCmpLt, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: leftRegister}, ir.IrRegister{Index: rightRegister})
		return regScratch
	case ">":
		c.emit(ir.OpCmpGt, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: leftRegister}, ir.IrRegister{Index: rightRegister})
		return regScratch
	case "<=":
		// a <= b is NOT (a > b); a >= b is NOT (a < b). (They used to be the
		// strict comparisons with swapped operands, which answer "false" when a == b.)
		c.emit(ir.OpCmpGt, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: leftRegister}, ir.IrRegister{Index: rightRegister})
		c.emit(ir.OpCmpEq, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: regZero})
		return regScratch
	case ">=":
		c.emit(ir.OpCmpLt, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: leftRegister}, ir.IrRegister{Index: rightRegister})
		c.emit(ir.OpCmpEq, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: regZero})
		return regScratch
	case "&&":
		c.emit(ir.OpAnd, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: leftRegister}, ir.IrRegister{Index: rightRegister})
		return regScratch
	case "||":
		c.emit(ir.OpAdd, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: leftRegister}, ir.IrRegister{Index: rightRegister})
		c.emit(ir.OpCmpNe, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: regZero})
		return regScratch
	case "&":
		c.emit(ir.OpAnd, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: leftRegister}, ir.IrRegister{Index: rightRegister})
		return regScratch
	default:
		fail("unsupported binary operator %q", operator)
		return leftRegister
	}
}

func (c *Compiler) emitAddOp(operator string, leftRegister int, rightRegister int, nibType nibtypechecker.NibType) int {
	switch operator {
	case "+%":
		c.emit(ir.OpAdd, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: leftRegister}, ir.IrRegister{Index: rightRegister})
		if nibType == nibtypechecker.TypeBCD {
			c.emitComment("bcd +%: backend should emit DAA after ADD")
			c.emit(ir.OpAndImm, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: regScratch}, ir.IrImmediate{Value: 255})
		} else if nibType == nibtypechecker.TypeU4 {
			c.emit(ir.OpAndImm, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: regScratch}, ir.IrImmediate{Value: 15})
		} else {
			c.emit(ir.OpAndImm, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: regScratch}, ir.IrImmediate{Value: 255})
		}
		return regScratch
	case "-":
		c.emit(ir.OpSub, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: leftRegister}, ir.IrRegister{Index: rightRegister})
		return regScratch
	case "+":
		c.emit(ir.OpAdd, ir.IrRegister{Index: regScratch}, ir.IrRegister{Index: leftRegister}, ir.IrRegister{Index: rightRegister})
		return regScratch
	case "+?":
		// A plain ADD would silently WRAP instead of saturating (15 +? 1 = 0).
		fail("saturating addition '+?' is not implemented")
		return leftRegister
	default:
		fail("unsupported arithmetic operator %q", operator)
		return leftRegister
	}
}

func unwrapTopDecl(child *parser.ASTNode) *parser.ASTNode {
	for _, grandchild := range child.Children {
		if node, ok := grandchild.(*parser.ASTNode); ok {
			return node
		}
	}
	return nil
}

func childNodes(node *parser.ASTNode) []*parser.ASTNode {
	out := []*parser.ASTNode{}
	for _, child := range node.Children {
		if childNode, ok := child.(*parser.ASTNode); ok {
			out = append(out, childNode)
		}
	}
	return out
}

func expressionChildren(node *parser.ASTNode) []*parser.ASTNode {
	out := []*parser.ASTNode{}
	for _, child := range childNodes(node) {
		if isExpressionNode(child) {
			out = append(out, child)
		}
	}
	return out
}

func isExpressionNode(node *parser.ASTNode) bool {
	switch node.RuleName {
	case "expr", "or_expr", "and_expr", "eq_expr", "cmp_expr", "add_expr", "bitwise_expr", "unary_expr", "primary", "call_expr":
		return true
	default:
		return false
	}
}

func tokenTypeName(token lexer.Token) string {
	if token.TypeName != "" {
		return token.TypeName
	}
	return token.Type.String()
}

func parseLiteral(value string, typeName string) (int, bool) {
	parsed, ok := parseUintLiteral(value, typeName)
	if !ok {
		return 0, false
	}
	if converted, ok := checkedIntFromUint(parsed); ok {
		return converted, true
	}
	return 0, false
}

func parseUintLiteral(value string, typeName string) (uint64, bool) {
	if typeName == "HEX_LIT" {
		parsed, err := strconv.ParseUint(value[2:], 16, 16)
		if err != nil {
			return 0, false
		}
		return parsed, true
	}
	parsed, err := strconv.ParseUint(value, 10, 16)
	if err != nil {
		return 0, false
	}
	return parsed, true
}

func checkedIntFromUint(value uint64) (int, bool) {
	maxInt := uint64(^uint(0) >> 1)
	if value > maxInt {
		return 0, false
	}
	return int(value), true
}

func extractConstInt(subject any) int {
	switch value := subject.(type) {
	case lexer.Token:
		typeName := tokenTypeName(value)
		if typeName == "INT_LIT" || typeName == "HEX_LIT" {
			if parsed, ok := parseLiteral(value.Value, typeName); ok {
				return parsed
			}
		}
	case *parser.ASTNode:
		for _, child := range value.Children {
			if intValue := extractConstInt(child); intValue != 0 {
				return intValue
			}
		}
	}
	return 0
}

func resolveTypeNode(node *parser.ASTNode) (nibtypechecker.NibType, bool) {
	for _, child := range node.Children {
		if token, ok := child.(lexer.Token); ok {
			return nibtypechecker.ParseTypeName(token.Value)
		}
	}
	return "", false
}

func hasFunctionNamed(ast *parser.ASTNode, name string) bool {
	for _, child := range childNodes(ast) {
		inner := unwrapTopDecl(child)
		if inner == nil || inner.RuleName != "fn_decl" {
			continue
		}
		for _, part := range inner.Children {
			if token, ok := part.(lexer.Token); ok && tokenTypeName(token) == "NAME" && token.Value == name {
				return true
			}
		}
	}
	return false
}

func extractParams(node *parser.ASTNode) [][2]string {
	params := [][2]string{}
	for _, child := range childNodes(node) {
		if child.RuleName == "param_list" {
			for _, param := range childNodes(child) {
				if param.RuleName != "param" {
					continue
				}
				name := ""
				typeName := ""
				for _, part := range param.Children {
					switch value := part.(type) {
					case lexer.Token:
						if name == "" && tokenTypeName(value) == "NAME" {
							name = value.Value
						}
					case *parser.ASTNode:
						if value.RuleName == "type" {
							if parsed, ok := resolveTypeNode(value); ok {
								typeName = string(parsed)
							}
						}
					}
				}
				if name != "" {
					params = append(params, [2]string{name, typeName})
				}
			}
		}
	}
	return params
}

func typeSizeBytes(nibType nibtypechecker.NibType) int {
	if nibType == nibtypechecker.TypeU8 {
		return 2
	}
	return 1
}

func copyRegisters(source map[string]int) map[string]int {
	result := map[string]int{}
	for key, value := range source {
		result[key] = value
	}
	return result
}

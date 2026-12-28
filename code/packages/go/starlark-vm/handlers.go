// handlers.go -- one handler per bytecode instruction.
//
// The GenericVM knows nothing about Starlark: it fetches an instruction, looks
// its opcode up, and calls the handler registered here. Every handler either
// does exactly what the instruction says or panics with an *EvalError; none of
// them substitutes a default for something it cannot do.
//
// The stack, in the notation [bottom ... top]:
//
//	ADD               [a b]            -> [a+b]
//	BUILD_LIST n      [x1 .. xn]       -> [list]
//	BUILD_DICT n      [k1 v1 .. kn vn] -> [dict]
//	STORE_SUBSCRIPT   [v obj i]        -> []        obj[i] = v
//	LOAD_SLICE f      [obj lo? hi? st?]-> [slice]   bits of f say which exist
//	GET_ITER          [c]              -> [iter]
//	FOR_ITER t        [iter]           -> [iter x]  or [] and jump to t
//	LIST_APPEND k     [list k... x]    -> [list k...]
//	DICT_SET k        [dict k... k v]  -> [dict k...]
//	CALL_FUNCTION n   [f a1 .. an]     -> [result]
//	LOAD_MODULE i     []               -> [module]
//	IMPORT_FROM i     [module]         -> [module value]
package starlarkvm

import (
	op "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-ast-to-bytecode-compiler"
	vm "github.com/adhithyan15/coding-adventures/code/packages/go/virtual-machine"
)

// frame holds the local variables of one call, or, for a module's top level,
// the variables of its comprehensions.
type frame struct {
	slots  []Value
	names  []string // for error messages; may be shorter than slots
	parent *frame   // the frame a nested function closed over
}

// unbound marks a slot that has not been assigned yet. The compiler stores it
// too, to make a comprehension variable unreadable again.
type unbound = op.Unbound

func newFrame(names []string, parent *frame) *frame {
	f := &frame{slots: make([]Value, len(names)), names: names, parent: parent}
	for i := range f.slots {
		f.slots[i] = unbound{}
	}
	return f
}

// machine is the Starlark state of one GenericVM. All machines of one Thread
// share its budgets and output.
type machine struct {
	*thread
	v     *vm.GenericVM
	frame *frame
	base  int // stack height when the current function started
}

func (m *machine) pop() Value {
	if len(m.v.Stack) == 0 {
		fail("stack underflow")
	}
	return m.v.Pop()
}

// popN pops the top n values, in the order they were pushed.
func (m *machine) popN(n int) []Value {
	if n < 0 || n > len(m.v.Stack) {
		fail("stack underflow")
	}
	m.alloc(n, sizeElem)
	out := append([]Value(nil), m.v.Stack[len(m.v.Stack)-n:]...)
	m.v.Stack = m.v.Stack[:len(m.v.Stack)-n]
	return out
}

// below returns the value k places under the top of the stack.
func (m *machine) below(k int) Value {
	if k < 0 || k >= len(m.v.Stack) {
		fail("stack underflow")
	}
	return m.v.Stack[len(m.v.Stack)-1-k]
}

func (m *machine) push(x Value) {
	m.v.Push(x)
}

// intOperand reads a numeric operand; absent means 0.
func intOperand(instr vm.Instruction) int {
	if instr.Operand == nil {
		return 0
	}
	n, ok := instr.Operand.(int)
	if !ok {
		fail("opcode 0x%02x: operand %v is not a number", int(instr.Opcode), instr.Operand)
	}
	return n
}

// action is a handler that always moves on to the next instruction.
type action func(m *machine, instr vm.Instruction, code vm.CodeObject)

// jumper is a handler that sets the program counter itself.
type jumper = action

func binaryOp(operator string) action {
	return func(m *machine, instr vm.Instruction, _ vm.CodeObject) {
		y := m.pop()
		x := m.pop()
		// An operand of true marks an augmented assignment: += and |= change a
		// list or dict in place, so every holder of it sees the change.
		if instr.Operand == true {
			m.push(m.augmented(operator, x, y))
			return
		}
		m.push(m.binary(operator, x, y))
	}
}

func unaryOp(operator string) action {
	return func(m *machine, _ vm.Instruction, _ vm.CodeObject) {
		m.push(m.unary(operator, m.pop()))
	}
}

func (m *machine) augmented(operator string, old, rhs Value) Value {
	switch c := old.(type) {
	case *List:
		if operator == "+" {
			items := m.elements(rhs)
			c.mutate()
			c.elems = append(c.elems, items...)
			return c
		}
	case *Dict:
		if other, ok := rhs.(*Dict); ok && operator == "|" {
			c.mutate()
			m.dictUpdate(c, other)
			return c
		}
	}
	return m.binary(operator, old, rhs)
}

func constant(code vm.CodeObject, instr vm.Instruction) interface{} {
	i := intOperand(instr)
	if i < 0 || i >= len(code.Constants) {
		fail("constant %d out of range", i)
	}
	return code.Constants[i]
}

func nameOperand(code vm.CodeObject, instr vm.Instruction) string {
	i := intOperand(instr)
	if i < 0 || i >= len(code.Names) {
		fail("name %d out of range", i)
	}
	return code.Names[i]
}

// ── Variables ──────────────────────────────────────────────────────────

func loadName(m *machine, instr vm.Instruction, code vm.CodeObject) {
	name := nameOperand(code, instr)
	if x, ok := m.v.Variables[name]; ok {
		m.push(x)
		return
	}
	if b, ok := universe[name]; ok {
		m.push(b)
		return
	}
	if reason, ok := unsupportedBuiltins[name]; ok {
		fail("unsupported builtin %s: %s", name, reason)
	}
	fail("name %s is not defined", name)
}

func storeName(m *machine, instr vm.Instruction, code vm.CodeObject) {
	m.v.Variables[nameOperand(code, instr)] = m.pop()
}

func (f *frame) load(slot int) Value {
	name := ""
	if slot >= 0 && slot < len(f.names) {
		name = f.names[slot]
	}
	if slot < 0 || slot >= len(f.slots) {
		fail("local variable %s referenced before assignment", name)
	}
	if _, missing := f.slots[slot].(unbound); missing {
		fail("local variable %s referenced before assignment", name)
	}
	return f.slots[slot]
}

func loadLocal(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	m.push(m.frame.load(intOperand(instr)))
}

func storeLocal(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	slot := intOperand(instr)
	if slot < 0 {
		fail("negative local slot")
	}
	for slot >= len(m.frame.slots) {
		m.alloc(1, sizeElem)
		m.frame.slots = append(m.frame.slots, unbound{})
	}
	m.frame.slots[slot] = m.pop()
}

func loadClosure(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	ref, ok := instr.Operand.(op.Ref)
	f := m.frame
	for i := 0; ok && i < ref.Depth && f != nil; i++ {
		f = f.parent
	}
	if !ok || f == nil {
		fail("invalid closure reference %v", instr.Operand)
	}
	m.push(f.load(ref.Slot))
}

// ── Collections ────────────────────────────────────────────────────────

func buildList(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	m.alloc(1, sizeEntry) // the list itself: an empty one is not free
	m.push(&List{elems: m.popN(intOperand(instr))})
}

func buildTuple(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	m.push(Tuple(m.popN(intOperand(instr))))
}

func buildDict(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	n := intOperand(instr)
	if n > len(m.v.Stack)/2 {
		fail("stack underflow")
	}
	items := m.popN(2 * n)
	d := m.newDict()
	for i := 0; i < len(items); i += 2 {
		if _, dup := m.dictGet(d, items[i]); dup {
			fail("duplicate key %s in dict literal", m.repr(items[i]))
		}
		m.dictSet(d, items[i], items[i+1])
	}
	m.push(d)
}

func listAppend(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	x := m.pop()
	list, ok := m.below(intOperand(instr)).(*List)
	if !ok {
		fail("LIST_APPEND needs a list")
	}
	list.mutate()
	m.alloc(1, sizeElem)
	list.elems = append(list.elems, x)
}

func dictSet(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	value := m.pop()
	key := m.pop()
	d, ok := m.below(intOperand(instr)).(*Dict)
	if !ok {
		fail("DICT_SET needs a dict")
	}
	m.dictSet(d, key, value)
}

func loadSubscript(m *machine, _ vm.Instruction, _ vm.CodeObject) {
	index := m.pop()
	m.push(m.index(m.pop(), index))
}

func storeSubscript(m *machine, _ vm.Instruction, _ vm.CodeObject) {
	index := m.pop()
	x := m.pop()
	value := m.pop()
	switch c := x.(type) {
	case *List:
		i := position(index, len(c.elems))
		c.mutate()
		c.elems[i] = value
	case *Dict:
		m.dictSet(c, index, value)
	default:
		fail("%s does not support item assignment", typeName(x))
	}
}

func loadSlice(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	flags := intOperand(instr)
	var parts [3]Value
	for bit := 2; bit >= 0; bit-- {
		if flags&(1<<bit) != 0 {
			parts[bit] = m.pop()
		}
	}
	m.push(m.slice(m.pop(), parts[0], parts[1], parts[2]))
}

func loadAttr(m *machine, instr vm.Instruction, code vm.CodeObject) {
	m.push(m.attribute(m.pop(), nameOperand(code, instr)))
}

func storeAttr(m *machine, _ vm.Instruction, _ vm.CodeObject) {
	fail("unsupported operation: values have no assignable attributes")
}

func storeClosure(m *machine, _ vm.Instruction, _ vm.CodeObject) {
	fail("unsupported operation: a function cannot rebind an enclosing function's variable")
}

// ── Loops ──────────────────────────────────────────────────────────────

func getIter(m *machine, _ vm.Instruction, _ vm.CodeObject) {
	items, done := m.iterate(m.pop())
	m.push(&StarlarkIterator{Items: items, done: done})
}

func (m *machine) iterator() *StarlarkIterator {
	it, ok := m.below(0).(*StarlarkIterator)
	if !ok {
		fail("no loop is running")
	}
	return it
}

func forIter(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	it := m.iterator()
	x, ok := it.Next()
	if !ok {
		it.release()
		m.pop()
		m.v.JumpTo(intOperand(instr))
		return
	}
	m.push(x)
	m.v.AdvancePC()
}

// breakLoop drops the loop's iterator and leaves the loop.
func breakLoop(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	target := intOperand(instr)
	m.iterator().release()
	m.pop()
	m.v.JumpTo(target)
}

func unpackSequence(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	n := intOperand(instr)
	items := m.elements(m.pop())
	if len(items) != n {
		fail("cannot unpack %d values into %d targets", len(items), n)
	}
	// Reversed, so that the first STORE takes the first item.
	for i := n - 1; i >= 0; i-- {
		m.push(items[i])
	}
}

// ── Jumps ──────────────────────────────────────────────────────────────

func jump(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	m.v.JumpTo(intOperand(instr))
}

// jumpIf pops the condition and jumps when its truth is want.
func jumpIf(want bool) jumper {
	return func(m *machine, instr vm.Instruction, _ vm.CodeObject) {
		if truth(m.pop()) == want {
			m.v.JumpTo(intOperand(instr))
			return
		}
		m.v.AdvancePC()
	}
}

// jumpIfOrPop implements "and" and "or": the deciding value stays on the stack.
func jumpIfOrPop(want bool) jumper {
	return func(m *machine, instr vm.Instruction, _ vm.CodeObject) {
		if truth(m.below(0)) == want {
			m.v.JumpTo(intOperand(instr))
			return
		}
		m.pop()
		m.v.AdvancePC()
	}
}

// ── Modules ────────────────────────────────────────────────────────────

func loadModule(m *machine, instr vm.Instruction, code vm.CodeObject) {
	label, ok := constant(code, instr).(string)
	if !ok {
		fail("load() label must be a string")
	}
	m.push(m.load(label))
}

func importFrom(m *machine, instr vm.Instruction, code vm.CodeObject) {
	name := nameOperand(code, instr)
	module, ok := m.below(0).(*Dict)
	if !ok {
		fail("IMPORT_FROM needs a module")
	}
	x, found := m.dictGet(module, name)
	if !found {
		fail("load(): module has no symbol %s", name)
	}
	m.push(x)
}

// ── Dispatch ───────────────────────────────────────────────────────────

var actions = map[vm.OpCode]action{
	op.OpLoadConst: func(m *machine, instr vm.Instruction, code vm.CodeObject) { m.push(constant(code, instr)) },
	op.OpPop:       func(m *machine, _ vm.Instruction, _ vm.CodeObject) { m.pop() },
	op.OpDup:       func(m *machine, _ vm.Instruction, _ vm.CodeObject) { m.push(m.below(0)) },
	op.OpLoadNone:  func(m *machine, _ vm.Instruction, _ vm.CodeObject) { m.push(nil) },
	op.OpLoadTrue:  func(m *machine, _ vm.Instruction, _ vm.CodeObject) { m.push(true) },
	op.OpLoadFalse: func(m *machine, _ vm.Instruction, _ vm.CodeObject) { m.push(false) },

	op.OpStoreName:    storeName,
	op.OpLoadName:     loadName,
	op.OpStoreLocal:   storeLocal,
	op.OpLoadLocal:    loadLocal,
	op.OpStoreClosure: storeClosure,
	op.OpLoadClosure:  loadClosure,

	op.OpAdd:      binaryOp("+"),
	op.OpSub:      binaryOp("-"),
	op.OpMul:      binaryOp("*"),
	op.OpDiv:      binaryOp("/"),
	op.OpFloorDiv: binaryOp("//"),
	op.OpMod:      binaryOp("%"),
	op.OpPower:    binaryOp("**"),
	op.OpNegate:   unaryOp("-"),
	op.OpBitAnd:   binaryOp("&"),
	op.OpBitOr:    binaryOp("|"),
	op.OpBitXor:   binaryOp("^"),
	op.OpBitNot:   unaryOp("~"),
	op.OpLShift:   binaryOp("<<"),
	op.OpRShift:   binaryOp(">>"),

	op.OpCmpEq:    binaryOp("=="),
	op.OpCmpNe:    binaryOp("!="),
	op.OpCmpLt:    binaryOp("<"),
	op.OpCmpGt:    binaryOp(">"),
	op.OpCmpLe:    binaryOp("<="),
	op.OpCmpGe:    binaryOp(">="),
	op.OpCmpIn:    binaryOp("in"),
	op.OpCmpNotIn: binaryOp("not in"),
	op.OpNot:      unaryOp("not"),

	op.OpBuildList:      buildList,
	op.OpBuildDict:      buildDict,
	op.OpBuildTuple:     buildTuple,
	op.OpListAppend:     listAppend,
	op.OpDictSet:        dictSet,
	op.OpLoadSubscript:  loadSubscript,
	op.OpStoreSubscript: storeSubscript,
	op.OpLoadAttr:       loadAttr,
	op.OpStoreAttr:      storeAttr,
	op.OpLoadSlice:      loadSlice,

	op.OpGetIter:        getIter,
	op.OpUnpackSequence: unpackSequence,

	op.OpLoadModule: loadModule,
	op.OpImportFrom: importFrom,
}

// jumpers set the program counter themselves. They are filled in by init
// because a call runs a nested execution loop, which dispatches through here.
var jumpers = map[vm.OpCode]jumper{}

func init() {
	for code, h := range map[vm.OpCode]jumper{
		op.OpJump:             jump,
		op.OpJumpIfFalse:      jumpIf(false),
		op.OpJumpIfTrue:       jumpIf(true),
		op.OpJumpIfFalseOrPop: jumpIfOrPop(false),
		op.OpJumpIfTrueOrPop:  jumpIfOrPop(true),
		op.OpBreak:            breakLoop,
		op.OpContinue:         jump,
		op.OpForIter:          forIter,
		op.OpMakeFunction:     makeFunction,
		op.OpCallFunction:     callFunction,
		op.OpCallFunctionKW:   callFunctionKW,
		op.OpReturnValue:      returnValue,
		op.OpHalt:             func(m *machine, _ vm.Instruction, _ vm.CodeObject) { m.v.Halted = true },
	} {
		jumpers[code] = h
	}
}

func (m *machine) register() {
	for code, run := range actions {
		m.v.RegisterOpcode(code, func(v *vm.GenericVM, instr vm.Instruction, c vm.CodeObject) *string {
			m.step(1)
			run(m, instr, c)
			v.AdvancePC()
			return nil
		})
	}
	for code, run := range jumpers {
		m.v.RegisterOpcode(code, func(_ *vm.GenericVM, instr vm.Instruction, c vm.CodeObject) *string {
			m.step(1)
			run(m, instr, c)
			return nil
		})
	}
	// PRINT_VALUE is the one instruction whose result is output.
	m.v.RegisterOpcode(op.OpPrintValue, func(v *vm.GenericVM, _ vm.Instruction, _ vm.CodeObject) *string {
		m.step(1)
		text := m.str(m.pop())
		m.emit(text)
		v.AdvancePC() // the VM adds the returned text to its own Output
		return &text
	})
}

// call.go -- making and calling functions.
//
// A call of a Starlark function runs its code object on the same GenericVM:
// the caller's program counter, frame and globals are set aside, a fresh frame
// holds the arguments, and RETURN_VALUE hands one value back.
package starlarkvm

import (
	vm "github.com/adhithyan15/coding-adventures/code/packages/go/virtual-machine"
)

// kwarg is one name=value argument.
type kwarg struct {
	name  string
	value Value
}

// makeFunction builds a function from the description the compiler put in the
// constants: its code, its parameters and its local variable names. The
// default values are on the stack.
func makeFunction(m *machine, instr vm.Instruction, code vm.CodeObject) {
	info, ok := constant(code, instr).(map[string]interface{})
	body, haveCode := info["code"].(vm.CodeObject)
	if !ok || !haveCode {
		fail("MAKE_FUNCTION needs a function description")
	}
	f := &StarlarkFunction{Code: body, parent: m.frame, globals: m.v.Variables}
	f.Name, _ = info["name"].(string)
	f.params, _ = info["params"].([]string)
	f.stars, _ = info["stars"].([]string)
	f.hasDef, _ = info["has_default"].([]bool)
	f.locals, _ = info["locals"].([]string)
	if len(f.stars) != len(f.params) || len(f.hasDef) != len(f.params) || len(f.locals) < len(f.params) {
		fail("MAKE_FUNCTION: inconsistent function description")
	}
	count, _ := info["default_count"].(int)
	values := m.popN(count)
	f.defaults = make([]Value, len(f.params))
	for i, has := range f.hasDef {
		if has {
			if len(values) == 0 {
				fail("MAKE_FUNCTION: too few default values")
			}
			f.defaults[i], values = values[0], values[1:]
		}
	}
	m.alloc(1, sizeEntry) // the closure itself
	m.alloc(len(f.params), sizeElem)
	m.push(f)
	m.v.AdvancePC()
}

func callFunction(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	args := m.popN(intOperand(instr))
	m.invoke(args, nil)
}

// callFunctionKW reads how each value on the stack was written: "" is
// positional, "*" and "**" are unpacked, anything else is a keyword.
func callFunctionKW(m *machine, instr vm.Instruction, _ vm.CodeObject) {
	shape, ok := instr.Operand.([]string)
	if !ok {
		fail("CALL_FUNCTION_KW needs the argument names")
	}
	values := m.popN(len(shape))
	var args []Value
	var kwargs []kwarg
	seen := map[string]bool{}
	named := func(name string, x Value) {
		if seen[name] {
			fail("keyword argument %s given twice", name)
		}
		seen[name] = true
		kwargs = append(kwargs, kwarg{name, x})
	}
	for i, kind := range shape {
		switch kind {
		case "":
			args = append(args, values[i])
		case "*":
			args = append(args, m.elements(values[i])...)
		case "**":
			d, ok := values[i].(*Dict)
			if !ok {
				fail("** needs a dict, not %s", typeName(values[i]))
			}
			// Charged before the walk: a builtin may refuse the first name.
			m.step(len(d.keys))
			m.alloc(len(d.keys), sizeEntry)
			for j, k := range d.keys {
				name, ok := k.(string)
				if !ok {
					fail("** keys must be strings")
				}
				named(name, d.values[j])
			}
		default:
			named(kind, values[i])
		}
	}
	m.invoke(args, kwargs)
}

// invoke calls the value on top of the stack and replaces it with the result.
func (m *machine) invoke(args []Value, kwargs []kwarg) {
	fn := m.pop()
	resume := m.v.PC + 1
	printed := len(m.output)
	result := m.call(fn, args, kwargs)
	// Text printed by a builtin also belongs to this VM's output. A Starlark
	// function has already added its own.
	if _, builtin := fn.(*Builtin); builtin {
		m.v.Output = append(m.v.Output, m.output[printed:]...)
	}
	m.push(result)
	m.v.PC = resume
}

// call calls any callable value. Builtins such as sorted(key=f) use it too.
func (m *machine) call(fn Value, args []Value, kwargs []kwarg) Value {
	m.step(1)
	switch f := fn.(type) {
	case *Builtin:
		// The builtin may call back into this machine (key= functions).
		previous := m.thread.current
		m.thread.current = m
		defer func() { m.thread.current = previous }()
		return f.fn(m.thread, args, kwargs)
	case *StarlarkFunction:
		return m.run(f, args, kwargs)
	}
	fail("%s is not callable", typeName(fn))
	return nil
}

// run executes a Starlark function to completion.
func (m *machine) run(f *StarlarkFunction, args []Value, kwargs []kwarg) Value {
	if len(f.Code.Instructions) == 0 {
		fail("function %s has no code", f.Name)
	}
	// Two values made by one def share their instructions, so this also
	// catches recursion through a second closure of the same function.
	identity := &f.Code.Instructions[0]
	switch {
	case m.active[identity]:
		fail("function %s called recursively; recursion is not allowed", f.Name)
	case m.depth >= m.maxDepth:
		exceeded("call depth above %d", m.maxDepth)
	}
	locals := m.bind(f, args, kwargs)

	v := m.v
	pc, globals, callerFrame, base := v.PC, v.Variables, m.frame, m.base
	m.active[identity] = true
	m.depth++
	v.PC, v.Variables, m.frame, m.base = 0, f.globals, locals, len(v.Stack)
	defer func() {
		delete(m.active, identity)
		m.depth--
		v.PC, v.Variables, m.frame, m.base, v.Halted = pc, globals, callerFrame, base, false
	}()
	height := m.base
	v.RunUntraced(f.Code)
	if len(v.Stack) != height+1 {
		fail("function %s did not return a value", f.Name)
	}
	return m.pop()
}

// returnValue ends the current function, abandoning any loops still running.
func returnValue(m *machine, _ vm.Instruction, _ vm.CodeObject) {
	result := m.pop()
	for len(m.v.Stack) > m.base {
		if it, ok := m.pop().(*StarlarkIterator); ok {
			it.release()
		}
	}
	m.push(result)
	m.v.Halted = true
}

// bind matches arguments to parameters and returns the new frame.
func (m *machine) bind(f *StarlarkFunction, args []Value, kwargs []kwarg) *frame {
	m.alloc(len(f.locals), sizeElem)
	locals := newFrame(f.locals, f.parent)
	given := make([]bool, len(f.params))
	set := func(i int, x Value) { locals.slots[i], given[i] = x, true }

	var extra *Dict
	rest, starSeen, next := -1, false, 0
	for i, star := range f.stars {
		switch star {
		case "*":
			rest, starSeen = i, true
		case "**":
			extra = m.newDict()
			set(i, extra)
		default:
			if !starSeen && next < len(args) {
				set(i, args[next])
				next++
			}
		}
	}
	if rest >= 0 {
		m.alloc(len(args)-next, sizeElem)
		set(rest, Tuple(append([]Value{}, args[next:]...)))
	} else if next < len(args) {
		fail("%s() takes %d positional arguments but %d were given", f.Name, next, len(args))
	}
	for _, kw := range kwargs {
		m.step(len(f.params))
		matched := false
		for i, name := range f.params {
			if f.stars[i] == "" && name == kw.name {
				if given[i] {
					fail("%s() got two values for argument %s", f.Name, kw.name)
				}
				set(i, kw.value)
				matched = true
			}
		}
		if !matched {
			if extra == nil {
				fail("%s() got an unexpected keyword argument %s", f.Name, kw.name)
			}
			m.dictSet(extra, kw.name, kw.value)
		}
	}
	for i, name := range f.params {
		if given[i] || f.stars[i] != "" {
			continue
		}
		if !f.hasDef[i] {
			fail("%s() missing required argument %s", f.Name, name)
		}
		set(i, f.defaults[i])
	}
	return locals
}

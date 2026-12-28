// scope.go -- where a name lives.
//
// Starlark decides this before a program runs:
//
//	a function's local   assigned anywhere in its body, or a parameter
//	an enclosing local   a local of a function (or comprehension) around this one
//	a global or builtin  everything else, looked up when the line executes
//
// so in
//
//	def f():
//	    return g          # g: global, may be defined after f
//
// the name g compiles to LOAD_NAME, while a parameter compiles to LOAD_LOCAL
// with a slot number, and a name of the function around compiles to
// LOAD_CLOSURE {how many functions out, slot}.
//
// A comprehension has its own variables. They get fresh slots in the frame of
// whatever contains the comprehension, and are visible only inside it.
package starlarkcompiler

// scope describes the module (function == false) or one function.
type scope struct {
	function bool
	locals   map[string]int // name -> slot
	slots    []string       // slot -> name, for error messages
	parent   *scope
	// comprehensions maps the variables of the comprehensions being compiled,
	// innermost last.
	comprehensions []map[string]int
	// temps are two slots reused by "x[i] += v".
	temps []int
}

func (s *scope) newSlot(name string) int {
	s.slots = append(s.slots, name)
	return len(s.slots) - 1
}

// declare gives a function local its slot, once.
func (s *scope) declare(name string) {
	if s.locals == nil {
		s.locals = map[string]int{}
	}
	if _, ok := s.locals[name]; !ok {
		s.locals[name] = s.newSlot(name)
	}
}

// find looks for name among this scope's own variables.
func (s *scope) find(name string) (int, bool) {
	for i := len(s.comprehensions) - 1; i >= 0; i-- {
		if slot, ok := s.comprehensions[i][name]; ok {
			return slot, true
		}
	}
	slot, ok := s.locals[name]
	return slot, ok
}

// load emits the instruction that pushes the value of name.
func (c *StarlarkCompiler) load(name string) {
	for s, depth := c.scope, 0; s != nil; s, depth = s.parent, depth+1 {
		if slot, ok := s.find(name); ok {
			if depth == 0 {
				c.emit(OpLoadLocal, slot)
			} else {
				c.emit(OpLoadClosure, Ref{Depth: depth, Slot: slot})
			}
			return
		}
	}
	c.emit(OpLoadName, c.addName(name))
}

// store emits the instruction that pops the top of the stack into name.
func (c *StarlarkCompiler) store(name string) {
	if slot, ok := c.scope.find(name); ok {
		c.emit(OpStoreLocal, slot)
		return
	}
	c.emit(OpStoreName, c.addName(name))
}

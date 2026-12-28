// Package starlarkvm executes Starlark bytecode on the generic virtual machine.
//
// A Thread is one evaluation: it owns the resource budgets, the collected
// output and the values every module of that evaluation shares. Thread.Run
// executes one compiled module; a load() inside it calls Config.Load, which
// normally compiles another file and runs it on the same Thread.
//
//	thread := NewThread(Config{Load: loader})
//	module, err := thread.Run(code)
//	values, err := module.Variables()
//
// The package has no host access: files, and everything else, reach it only
// through Config.
package starlarkvm

import (
	starlarkcompiler "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-ast-to-bytecode-compiler"
	vm "github.com/adhithyan15/coding-adventures/code/packages/go/virtual-machine"
)

// Config is what the host gives an evaluation.
type Config struct {
	// Limits bounds the evaluation; zero fields take their defaults.
	Limits Limits
	// Predeclared names are visible to every module, frozen. Values may be nil,
	// bool, int, float64, string, []interface{}, []string or
	// map[string]interface{}.
	Predeclared map[string]interface{}
	// Load returns the module a load() label names. When nil, load() fails.
	Load func(label string) (*Module, error)
}

// thread is the state shared by every machine of one evaluation.
type thread struct {
	config    Config
	limits    Limits
	maxDepth  int
	steps     int
	allocated int
	depth     int
	active    map[*vm.Instruction]bool // functions on the call stack
	output    []string
	current   *machine // the machine a running builtin was called from
}

// Thread is one evaluation and its budgets.
type Thread struct{ state *thread }

// NewThread prepares an evaluation.
func NewThread(config Config) *Thread {
	limits := config.Limits.WithDefaults()
	return &Thread{&thread{
		config: config, limits: limits, maxDepth: limits.MaxCallDepth,
		active: map[*vm.Instruction]bool{},
	}}
}

// Module is what running one file produced. Its values are frozen.
type Module struct {
	thread  *thread
	globals map[string]Value
	exports *Dict
	Code    vm.CodeObject
}

// Output is everything printed so far, by every module of the evaluation.
func (t *Thread) Output() []string { return t.state.output }

// Run executes a module. Every failure is returned as an *EvalError.
func (t *Thread) Run(code vm.CodeObject) (module *Module, err error) {
	th := t.state
	err = guard(func() {
		v := vm.NewGenericVM()
		m := &machine{thread: th, v: v, frame: &frame{}}
		m.register()
		for name, x := range th.config.Predeclared {
			v.Variables[name] = th.importValue(x, 0)
		}
		v.RunUntraced(code)
		roots := make([]Value, 0, len(v.Variables))
		exports := newDict()
		exported := exportedNames(code)
		for name, x := range v.Variables {
			roots = append(roots, x)
			if exported[name] {
				th.dictSet(exports, name, x)
			}
		}
		freeze(append(roots, exports))
		module = &Module{thread: th, globals: v.Variables, exports: exports, Code: code}
	})
	if err != nil {
		return nil, err
	}
	return module, nil
}

// exportedNames are the names a module defines itself: every STORE_NAME other
// than the one that binds an imported symbol.
func exportedNames(code vm.CodeObject) map[string]bool {
	out := map[string]bool{}
	for i, instr := range code.Instructions {
		n, ok := instr.Operand.(int)
		if instr.Opcode != starlarkcompiler.OpStoreName || !ok || n < 0 || n >= len(code.Names) {
			continue
		}
		if i == 0 || code.Instructions[i-1].Opcode != starlarkcompiler.OpImportFrom {
			out[code.Names[n]] = true
		}
	}
	return out
}

// Variables converts the module's globals to plain Go values: lists and tuples
// become []interface{}, dicts become map[string]interface{} (keys that are not
// all strings are shown as Starlark would print them).
func (m *Module) Variables() (out map[string]interface{}, err error) {
	err = guard(func() {
		out = make(map[string]interface{}, len(m.globals))
		for name, x := range m.globals {
			out[name] = m.thread.exportValue(x, 0)
		}
	})
	if err != nil {
		return nil, err
	}
	return out, nil
}

// load resolves a label through the host and returns the module's exports.
func (m *machine) load(label string) *Dict {
	if m.config.Load == nil {
		fail("load() called but no file resolver configured: %s", label)
	}
	module, err := m.config.Load(label)
	if err != nil {
		// The host's error keeps its own kind and text.
		panic(err)
	}
	if module == nil {
		fail("load(): no module for %s", label)
	}
	return module.exports
}

// CreateStarlarkVM returns a GenericVM that executes Starlark bytecode, with an
// optional maximum call depth. It is for tools that single-step or trace
// bytecode: it has no loader and no predeclared names, and errors are panics of
// type *EvalError. To evaluate a program, use a Thread or ExecuteStarlark.
func CreateStarlarkVM(maxRecursionDepth ...int) *vm.GenericVM {
	result, _ := StartNew[*vm.GenericVM]("starlark-vm.CreateStarlarkVM", nil,
		func(op *Operation[*vm.GenericVM], rf *ResultFactory[*vm.GenericVM]) *OperationResult[*vm.GenericVM] {
			v := vm.NewGenericVM()
			th := NewThread(Config{}).state
			if len(maxRecursionDepth) > 0 {
				th.maxDepth = maxRecursionDepth[0]
			}
			depth := th.maxDepth
			v.SetMaxRecursionDepth(&depth)
			m := &machine{thread: th, v: v, frame: &frame{}}
			m.register()
			return rf.Generate(true, false, v)
		}).GetResult()
	return result
}

// ExecuteStarlark compiles and runs a program that uses no load().
func ExecuteStarlark(source string) (*StarlarkResult, error) {
	return StartNew[*StarlarkResult]("starlark-vm.ExecuteStarlark", nil,
		func(op *Operation[*StarlarkResult], rf *ResultFactory[*StarlarkResult]) *OperationResult[*StarlarkResult] {
			op.AddProperty("sourceLen", len(source))
			code, err := starlarkcompiler.CompileStarlark(source)
			if err != nil {
				return rf.Fail(nil, SyntaxFailure(err))
			}
			thread := NewThread(Config{})
			module, err := thread.Run(code)
			if err != nil {
				return rf.Fail(nil, err)
			}
			variables, err := module.Variables()
			if err != nil {
				return rf.Fail(nil, err)
			}
			return rf.Generate(true, false, &StarlarkResult{Variables: variables, Output: thread.Output()})
		}).GetResult()
}

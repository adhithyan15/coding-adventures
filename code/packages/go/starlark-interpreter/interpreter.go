// interpreter.go -- Full Starlark pipeline: source -> lexer -> parser -> compiler -> VM -> result.
//
// ============================================================================
// OVERVIEW
// ============================================================================
//
// This package chains together every layer of the Starlark compilation and
// execution pipeline into a single, easy-to-use API.  It adds one critical
// feature that the lower layers don't provide: load() support.
//
// The pipeline looks like this:
//
//	Source Code (string)
//	    |
//	    v
//	starlark-lexer: tokenize
//	    |
//	    v
//	starlark-parser: parse into AST
//	    |
//	    v
//	starlark-ast-to-bytecode-compiler: compile to bytecode
//	    |
//	    v
//	starlark-vm: execute bytecode
//	    |
//	    v
//	StarlarkResult { Variables, Output, Traces }
//
// The starlark-vm package already provides ExecuteStarlark() which does steps
// 1-4 in one call.  So why do we need an interpreter package?
//
// The answer is load().  Starlark's load() statement imports symbols from
// another file:
//
//	load("helpers.star", "double", "triple")
//	result = double(21)  # 42
//
// When the VM encounters a LOAD_MODULE opcode, it needs to:
//  1. Resolve the file label to actual source code.
//  2. Compile and execute that source code (recursively).
//  3. Extract the exported symbols.
//  4. Make them available to the importing program.
//
// The starlark-vm's default LOAD_MODULE handler just pushes an empty dict
// (a no-op stub).  This interpreter overrides that handler to actually
// resolve, compile, and execute loaded files.
//
// ============================================================================
// ARCHITECTURE
// ============================================================================
//
//	+---------------------------------------------------------------+
//	|                    StarlarkInterpreter                        |
//	|                                                               |
//	|  FileResolver: how to find source code for load() labels      |
//	|  loadCache:    avoid re-executing the same file twice         |
//	|  MaxRecursionDepth: safety limit on call stack                |
//	|                                                               |
//	|  Interpret(source) ----+                                      |
//	|                        |                                      |
//	|                        v                                      |
//	|  +---------------------------------------------------+       |
//	|  | starlark-ast-to-bytecode-compiler.CompileStarlark  |       |
//	|  +---------------------------------------------------+       |
//	|                        |                                      |
//	|                        v                                      |
//	|  +---------------------------------------------------+       |
//	|  | starlark-vm.CreateStarlarkVM (GenericVM)           |       |
//	|  |   - 59 opcode handlers pre-registered              |       |
//	|  |   - 23 builtins pre-registered                     |       |
//	|  |   - LOAD_MODULE handler OVERRIDDEN by interpreter  |       |
//	|  +---------------------------------------------------+       |
//	|                        |                                      |
//	|                        v                                      |
//	|  +---------------------------------------------------+       |
//	|  | GenericVM.Execute(code)                            |       |
//	|  |   If LOAD_MODULE is encountered:                   |       |
//	|  |     -> FileResolver finds the source               |       |
//	|  |     -> Recursive Interpret() call                  |       |
//	|  |     -> Result cached in loadCache                  |       |
//	|  |     -> Module variables pushed onto stack           |       |
//	|  +---------------------------------------------------+       |
//	|                        |                                      |
//	|                        v                                      |
//	|              StarlarkResult                                   |
//	+---------------------------------------------------------------+
//
// ============================================================================
// LOAD() CACHING
// ============================================================================
//
// If the same file is loaded by multiple modules, we don't want to execute
// it multiple times.  The loadCache maps file labels to their resulting
// variable maps.  On first load, the file is compiled and executed; on
// subsequent loads, the cached variables are returned immediately.
//
// This is exactly how Python's import system works: each module is executed
// once and cached in sys.modules.
//
//	First load("math.star", "PI"):
//	  1. Check cache -> miss
//	  2. Resolve "math.star" -> source code
//	  3. Compile and execute -> {PI: 3.14159, ...}
//	  4. Store in cache: loadCache["math.star"] = {PI: 3.14159, ...}
//	  5. Push the dict onto the stack
//
//	Second load("math.star", "E"):
//	  1. Check cache -> hit! -> {PI: 3.14159, ...}
//	  2. Push the cached dict onto the stack (no re-execution)
//
// ============================================================================
// USAGE EXAMPLES
// ============================================================================
//
// Simple execution (no load() needed):
//
//	result, err := starlarkinterpreter.Interpret("x = 1 + 2\n")
//	fmt.Println(result.Variables["x"])  // 3
//
// Execution with load() support:
//
//	files := map[string]string{
//	    "helpers.star": "def double(n):\n    return n * 2\n",
//	}
//	resolver := starlarkinterpreter.DictResolver(files)
//	result, err := starlarkinterpreter.Interpret(
//	    `load("helpers.star", "double")` + "\n" +
//	    "x = double(21)\n",
//	    resolver,
//	)
//	fmt.Println(result.Variables["x"])  // 42
//
// Using the struct API for more control:
//
//	interp := starlarkinterpreter.NewInterpreter(
//	    starlarkinterpreter.WithFileResolver(resolver),
//	    starlarkinterpreter.WithMaxRecursionDepth(500),
//	)
//	result, err := interp.Interpret(source)
package starlarkinterpreter

import (
	"errors"
	"fmt"
	"path"
	"strings"

	starlarkcompiler "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-ast-to-bytecode-compiler"
	starlarklexer "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-lexer"
	starlarkvm "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-vm"
	vm "github.com/adhithyan15/coding-adventures/code/packages/go/virtual-machine"
)

// ============================================================================
// FILE RESOLVER
// ============================================================================
//
// A FileResolver maps a load() label (like "helpers.star" or "//pkg:defs.bzl")
// to the actual source code of that file.  This is the interpreter's "file
// system" -- it decides where code lives.
//
// Why a function type instead of always reading from disk?
//
//   1. Testability: in tests, you can use DictResolver with a map of
//      filename -> source code.  No temp files needed.
//
//   2. Flexibility: a BUILD system might store files in memory, fetch
//      them from a network, or generate them on the fly.
//
//   3. Security: by controlling the resolver, you control what files
//      a Starlark program can access.  An empty resolver = no load()
//      allowed.

// FileResolver takes a load() label (e.g., "helpers.star") and returns
// the source code for that file.  If the file cannot be found, it returns
// an error.
type FileResolver func(label string) (string, error)

// DictResolver creates a FileResolver backed by a static map of
// label -> source code.  This is ideal for testing and for cases where
// all loaded files are known in advance.
//
// Example:
//
//	resolver := DictResolver(map[string]string{
//	    "math.star":    "PI = 3\n",
//	    "helpers.star":  "def double(n):\n    return n * 2\n",
//	})
//
//	// Now load("math.star", "PI") will find PI = 3
//	// And load("helpers.star", "double") will find the function
//
// If the label is not in the map, the resolver returns an error:
//
//	_, err := resolver("missing.star")
//	// err: "load(): file not found: missing.star"
func DictResolver(files map[string]string) FileResolver {
	return func(label string) (string, error) {
		content, ok := files[label]
		if !ok {
			return "", fmt.Errorf("load(): file not found: %s", label)
		}
		return content, nil
	}
}

// ============================================================================
// INTERPRETER OPTIONS (FUNCTIONAL OPTIONS PATTERN)
// ============================================================================
//
// Go's "functional options" pattern lets you configure a struct with
// a clean API:
//
//   interp := NewInterpreter(
//       WithFileResolver(resolver),
//       WithMaxRecursionDepth(500),
//   )
//
// Each option is a function that modifies the interpreter.  This avoids
// the "config struct with 20 fields" anti-pattern and makes it easy to
// add new options without breaking existing code.
// ════════════════════════════════════════════════════════════════════════
// OPTIONS
// ════════════════════════════════════════════════════════════════════════

// InterpreterOption configures a StarlarkInterpreter.
type InterpreterOption func(*StarlarkInterpreter)

// WithCompiler replaces the function that turns a source text into bytecode,
// for the source and every loaded file. The default is
// starlarkcompiler.CompileStarlark.
func WithCompiler(compile func(source string) (vm.CodeObject, error)) InterpreterOption {
	return func(interp *StarlarkInterpreter) { interp.compile = compile }
}

// WithFileResolver says where load() finds its files.
func WithFileResolver(resolver FileResolver) InterpreterOption {
	return func(i *StarlarkInterpreter) {
		i.FileResolver = resolver
	}
}

// WithMaxRecursionDepth bounds how deeply function calls may nest.
func WithMaxRecursionDepth(depth int) InterpreterOption {
	return func(i *StarlarkInterpreter) {
		i.MaxRecursionDepth = depth
	}
}

// WithGlobals predeclares names, such as _ctx, in the file and in every file it
// loads. Their values are frozen.
func WithGlobals(globals map[string]interface{}) InterpreterOption {
	return func(i *StarlarkInterpreter) {
		i.Globals = globals
	}
}

// WithLimits replaces the resource limits; zero fields keep their defaults.
func WithLimits(limits starlarkvm.Limits) InterpreterOption {
	return func(i *StarlarkInterpreter) {
		i.Limits = limits
	}
}

// ════════════════════════════════════════════════════════════════════════
// THE INTERPRETER
// ════════════════════════════════════════════════════════════════════════

// EvalError is what every failure of an evaluation is.
type EvalError = starlarkvm.EvalError

// StarlarkInterpreter runs source through the compiler and the VM, and gives
// load() its meaning. It caches loaded modules, so it must not be used from
// several goroutines at once.
type StarlarkInterpreter struct {
	FileResolver      FileResolver
	MaxRecursionDepth int
	Globals           map[string]interface{}
	Limits            starlarkvm.Limits
	// loadCache holds each loaded module; nil marks one still being loaded.
	loadCache map[string]*starlarkvm.Module

	// compile overrides the compiler; nil means the default.
	compile func(source string) (vm.CodeObject, error)
}

// NewInterpreter creates an interpreter.
func NewInterpreter(opts ...InterpreterOption) *StarlarkInterpreter {
	interp := &StarlarkInterpreter{
		MaxRecursionDepth: 200,
		loadCache:         make(map[string]*starlarkvm.Module),
	}
	for _, opt := range opts {
		opt(interp)
	}
	return interp
}

// ════════════════════════════════════════════════════════════════════════
// EVALUATION
// ════════════════════════════════════════════════════════════════════════

// evaluation is one call of Interpret: a thread and the files it has loaded.
type evaluation struct {
	interp *StarlarkInterpreter
	limits starlarkvm.Limits
	thread *starlarkvm.Thread
	loaded int
}

// Interpret evaluates a source text. Every failure, in it or in a file it
// loads, is returned as an *EvalError; nothing panics and no value is made up.
func (interp *StarlarkInterpreter) Interpret(source string) (*starlarkvm.StarlarkResult, error) {
	limits := interp.Limits
	if limits.MaxCallDepth <= 0 {
		limits.MaxCallDepth = interp.MaxRecursionDepth
	}
	e := &evaluation{interp: interp, limits: limits.WithDefaults()}
	e.thread = starlarkvm.NewThread(starlarkvm.Config{
		Limits:      e.limits,
		Predeclared: interp.Globals,
		Load:        e.load,
	})
	module, err := e.run(source)
	if err != nil {
		return nil, err
	}
	variables, err := module.Variables()
	if err != nil {
		return nil, err
	}
	return &starlarkvm.StarlarkResult{Variables: variables, Output: e.thread.Output()}, nil
}

// run checks a file's size, compiles it and executes it.
func (e *evaluation) run(source string) (*starlarkvm.Module, error) {
	if len(source) > e.limits.MaxSourceBytes {
		return nil, limitError("source is larger than %d bytes", e.limits.MaxSourceBytes)
	}
	if !strings.HasSuffix(source, "\n") {
		source += "\n"
	}
	if countTokens(source) > e.limits.MaxTokens {
		return nil, limitError("source has more than %d tokens", e.limits.MaxTokens)
	}
	compile := e.interp.compile
	if compile == nil {
		compile = starlarkcompiler.CompileStarlark
	}
	code, err := compile(source)
	if err != nil {
		return nil, starlarkvm.SyntaxFailure(err)
	}
	return e.thread.Run(code)
}

// countTokens returns 0 when the text cannot be lexed; the compiler, which
// lexes it again, reports why.
func countTokens(source string) (count int) {
	defer func() {
		if recover() != nil {
			count = 0
		}
	}()
	tokens, err := starlarklexer.TokenizeStarlarkChecked(source)
	if err != nil {
		return 0
	}
	return len(tokens)
}

func limitError(format string, limit int) error {
	return &EvalError{Kind: starlarkvm.LimitError, Msg: fmt.Sprintf(format, limit)}
}

func runtimeError(cause error, format string, args ...interface{}) error {
	return &EvalError{Kind: starlarkvm.RuntimeError, Msg: fmt.Sprintf(format, args...), Err: cause}
}

// load resolves one load() label: from the cache, or by running the file.
func (e *evaluation) load(label string) (module *starlarkvm.Module, err error) {
	// The cache is keyed by the label, so each file may be spelled one way
	// only. A backslash is a second separator on some hosts.
	if label != path.Clean(label) || strings.HasPrefix(label, "./") || strings.Contains(label, `\`) {
		return nil, runtimeError(nil, "load(): label %q is not a clean path; write it without \"./\", \"..\", doubled or backward slashes", label)
	}
	cache := e.interp.loadCache
	if module, exists := cache[label]; exists {
		if module == nil {
			return nil, runtimeError(nil, "load(): circular dependency detected: %s", label)
		}
		return module, nil
	}
	if e.interp.FileResolver == nil {
		return nil, runtimeError(nil, "load() called but no file resolver configured: %s", label)
	}
	e.loaded++
	if e.loaded > e.limits.MaxModules {
		return nil, limitError("more than %d files loaded", e.limits.MaxModules)
	}
	contents, err := e.interp.FileResolver(label)
	if err != nil {
		return nil, runtimeError(err, "load(%q): %v", label, err)
	}
	cache[label] = nil
	defer func() {
		if module == nil {
			delete(cache, label)
		}
	}()
	module, err = e.run(contents)
	if err != nil {
		var evalErr *EvalError
		if errors.As(err, &evalErr) && evalErr.File == "" {
			evalErr.File = label
		}
		return nil, err
	}
	cache[label] = module
	return module, nil
}

// InterpretFile reads a file from disk and executes it as Starlark code.
//
// This is a convenience wrapper around Interpret() for when your Starlark
// source lives in a file rather than a string.
//
// The path can be absolute or relative to the current working directory.
// The file must be valid UTF-8 text.
//
// If the file doesn't end with a newline, one is appended automatically.
// This is because the Starlark grammar requires a trailing newline
// (NEWLINE token) after the last statement.
func (interp *StarlarkInterpreter) InterpretFile(path string) (*starlarkvm.StarlarkResult, error) {
	return StartNew[*starlarkvm.StarlarkResult]("starlarkinterpreter.InterpretFile", nil,
		func(op *Operation[*starlarkvm.StarlarkResult], rf *ResultFactory[*starlarkvm.StarlarkResult]) *OperationResult[*starlarkvm.StarlarkResult] {
			data, err := op.File.ReadFile(path)
			if err != nil {
				return rf.Fail(nil, err)
			}
			result, err := interp.Interpret(string(data))
			if err != nil {
				return rf.Fail(nil, err)
			}
			return rf.Generate(true, false, result)
		}).GetResult()
}

// ============================================================================
// LOAD HANDLER -- The heart of load() support
// ============================================================================
//
// When the compiler encounters a load() statement like:
//
//   load("helpers.star", "double", "triple")
//
// It emits these instructions:
//
//   LOAD_MODULE  <index-into-constants>   (constants[index] = "helpers.star")
//   DUP                                    (duplicate module dict on stack)
//   IMPORT_FROM  <name-index>              (names[index] = "double")
//   STORE_NAME   <name-index>              (store "double" in variables)
//   DUP
//   IMPORT_FROM  <name-index>              (names[index] = "triple")
//   STORE_NAME   <name-index>              (store "triple" in variables)
//   POP                                    (discard the module dict)
//
// The IMPORT_FROM handler is already implemented in starlark-vm/handlers.go.
// It peeks at the dict on top of stack and extracts the named symbol.
//
// We only need to override LOAD_MODULE to:
//   1. Read the module path from constants (not names!).
//   2. Check the cache.
//   3. If not cached, resolve the file and recursively interpret it.
//   4. Push the module's variables as a dict onto the stack.

// Interpret executes Starlark source code with an optional file resolver.
//
// This is the simplest way to run Starlark code:
//
//	result, err := starlarkinterpreter.Interpret("x = 42\n")
//
// With a resolver for load() support:
//
//	resolver := starlarkinterpreter.DictResolver(files)
//	result, err := starlarkinterpreter.Interpret(source, resolver)
func Interpret(source string, resolver ...FileResolver) (*starlarkvm.StarlarkResult, error) {
	opts := []InterpreterOption{}
	if len(resolver) > 0 && resolver[0] != nil {
		opts = append(opts, WithFileResolver(resolver[0]))
	}
	interp := NewInterpreter(opts...)
	return interp.Interpret(source)
}

// InterpretFile reads and executes a Starlark file from disk.
//
//	result, err := starlarkinterpreter.InterpretFile("build.star")
//
// With a resolver for load() support:
//
//	resolver := starlarkinterpreter.DictResolver(files)
//	result, err := starlarkinterpreter.InterpretFile("build.star", resolver)
func InterpretFile(path string, resolver ...FileResolver) (*starlarkvm.StarlarkResult, error) {
	opts := []InterpreterOption{}
	if len(resolver) > 0 && resolver[0] != nil {
		opts = append(opts, WithFileResolver(resolver[0]))
	}
	interp := NewInterpreter(opts...)
	return interp.InterpretFile(path)
}

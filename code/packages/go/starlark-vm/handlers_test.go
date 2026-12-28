package starlarkvm

import (
	"errors"
	"testing"

	op "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-ast-to-bytecode-compiler"
	vm "github.com/adhithyan15/coding-adventures/code/packages/go/virtual-machine"
)

// failure runs code on a bare VM and returns the error it panicked with.
func failure(code vm.CodeObject) (err error) {
	v := CreateStarlarkVM()
	return guard(func() { v.Execute(code) })
}

// Every opcode the compiler defines has a handler, and no handler accepts
// nothing: run on an empty stack each one either succeeds without needing a
// value or fails with a typed error.
func TestEveryOpcodeIsHandled(t *testing.T) {
	succeedsOnAnEmptyStack := map[vm.OpCode]bool{
		op.OpLoadConst: true, op.OpLoadNone: true, op.OpLoadTrue: true, op.OpLoadFalse: true,
		op.OpBuildList: true, op.OpBuildTuple: true, op.OpBuildDict: true,
		op.OpJump: true, op.OpContinue: true, op.OpHalt: true, op.OpLoadName: true,
	}
	for code, name := range op.OpcodeName {
		_, simple := actions[code]
		_, jumps := jumpers[code]
		if !simple && !jumps && code != op.OpPrintValue {
			t.Errorf("%s has no handler", name)
			continue
		}
		err := failure(vm.CodeObject{
			Instructions: []vm.Instruction{{Opcode: code, Operand: operand(code)}},
			Constants:    []interface{}{"print"},
			Names:        []string{"print"},
		})
		var evalErr *EvalError
		switch {
		case succeedsOnAnEmptyStack[code]:
			if err != nil {
				t.Errorf("%s: %v", name, err)
			}
		case !errors.As(err, &evalErr):
			t.Errorf("%s: error %v, want an *EvalError", name, err)
		}
	}
}

func TestUnknownOpcodeAndBadOperandsAreErrors(t *testing.T) {
	load := vm.Instruction{Opcode: op.OpLoadNone}
	for name, instructions := range map[string][]vm.Instruction{
		"unknown opcode":    {{Opcode: 0x7e}},
		"text operand":      {{Opcode: op.OpJump, Operand: "x"}},
		"constant range":    {{Opcode: op.OpLoadConst, Operand: 3}},
		"name range":        {{Opcode: op.OpStoreName, Operand: 3}},
		"negative slot":     {load, {Opcode: op.OpStoreLocal, Operand: -1}},
		"unset slot":        {{Opcode: op.OpLoadLocal, Operand: 2}},
		"no closure":        {{Opcode: op.OpLoadClosure, Operand: op.Ref{Depth: 3}}},
		"not a closure ref": {{Opcode: op.OpLoadClosure, Operand: 1}},
		"append to None":    {load, load, {Opcode: op.OpListAppend}},
		"set in None":       {load, load, load, {Opcode: op.OpDictSet}},
		"iterate None":      {load, {Opcode: op.OpGetIter}},
		"for without loop":  {load, {Opcode: op.OpForIter}},
		"import from None":  {load, {Opcode: op.OpImportFrom}},
		"store attribute":   {{Opcode: op.OpStoreAttr}},
		"store closure":     {{Opcode: op.OpStoreClosure}},
		"call None":         {load, {Opcode: op.OpCallFunction}},
		"call shape":        {load, {Opcode: op.OpCallFunctionKW, Operand: 1}},
		"** not a dict":     {load, load, {Opcode: op.OpCallFunctionKW, Operand: []string{"**"}}},
		"make nothing":      {{Opcode: op.OpMakeFunction}},
		"dict underflow":    {{Opcode: op.OpBuildDict, Operand: 4}},
		"list underflow":    {{Opcode: op.OpBuildList, Operand: 4}},
		"load() of nothing": {{Opcode: op.OpLoadModule}},
	} {
		err := failure(vm.CodeObject{Instructions: instructions, Constants: []interface{}{1}, Names: []string{"a"}})
		if err == nil {
			t.Errorf("%s: no error", name)
		}
	}
}

// operand sends an unconditional jump past the end, not back to itself.
func operand(code vm.OpCode) interface{} {
	if code == op.OpJump || code == op.OpContinue {
		return 1
	}
	return nil
}

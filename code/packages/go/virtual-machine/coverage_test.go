package virtualmachine

import (
	"fmt"
	"testing"
)

func ins(op OpCode, operand ...interface{}) Instruction {
	if len(operand) == 0 {
		return Instruction{Opcode: op}
	}
	return Instruction{Opcode: op, Operand: operand[0]}
}

// Every opcode of the simple machine, and the values it treats as false.
func TestEveryOpcodeStep(t *testing.T) {
	code := AssembleCode([]Instruction{
		ins(OpLoadConst, 0), ins(OpDup), ins(OpPop), ins(OpStoreName, 0), ins(OpLoadName, 0),
		ins(OpStoreLocal, 1), ins(OpLoadLocal, 1), ins(OpLoadConst, 1), ins(OpSub),
		ins(OpLoadConst, 1), ins(OpMul), ins(OpLoadConst, 1), ins(OpDiv),
		ins(OpLoadConst, 1), ins(OpCmpEq), ins(OpLoadConst, 1), ins(OpCmpLt),
		ins(OpLoadConst, 1), ins(OpCmpGt), ins(OpPrint),
		ins(OpLoadConst, 2), ins(OpLoadConst, 2), ins(OpAdd), ins(OpJumpIfTrue, 0),
		ins(OpLoadConst, 3), ins(OpJumpIfFalse, 27), ins(OpPrint),
		ins(OpLoadConst, 1), ins(OpJumpIfFalse, 0), ins(OpLoadConst, 3), ins(OpJumpIfTrue, 0),
		ins(OpCall, 1), ins(OpJump, 33), ins(OpReturn),
	}, []interface{}{7, 2, "", nil}, []string{"x", "f"})
	machine := NewVirtualMachine()
	machine.Variables["f"] = AssembleCode([]Instruction{ins(OpLoadConst, 0), ins(OpReturn)}, []interface{}{1}, nil)
	machine.Execute(code)
	if !machine.Halted || len(machine.Output) != 1 {
		t.Fatalf("halted %v, output %v", machine.Halted, machine.Output)
	}
}

func TestReturnAndHalt(t *testing.T) {
	machine := NewVirtualMachine()
	machine.CallStack = []CallFrame{{ReturnAddress: 1}}
	machine.Execute(AssembleCode([]Instruction{ins(OpReturn), ins(OpHalt)}, nil, nil))
	if !machine.Halted || len(machine.CallStack) != 0 {
		t.Error("return then halt")
	}
}

func TestInvalidPrograms(t *testing.T) {
	for name, program := range map[string][]Instruction{
		"constant":     {ins(OpLoadConst, 3)},
		"dup":          {ins(OpDup)},
		"pop":          {ins(OpPop)},
		"name":         {ins(OpLoadName, 0)},
		"local":        {ins(OpLoadLocal, 3)},
		"divide":       {ins(OpLoadConst, 0), ins(OpLoadConst, 1), ins(OpDiv)},
		"add":          {ins(OpLoadConst, 0), ins(OpLoadConst, 2), ins(OpAdd)},
		"undefined":    {ins(OpCall, 0)},
		"not callable": {ins(OpLoadConst, 0), ins(OpStoreName, 0), ins(OpCall, 0)},
		"opcode":       {ins(OpCode(0x77))},
	} {
		func() {
			defer func() {
				if recover() == nil {
					t.Errorf("%s: no panic", name)
				}
			}()
			NewVirtualMachine().Execute(AssembleCode(program, []interface{}{1, 0, "s"}, []string{"v"}))
		}()
	}
}

func TestContextHandlerOutputAndFrozen(t *testing.T) {
	machine := NewGenericVM()
	text := "out"
	machine.RegisterContextOpcode(0x01, func(vm *GenericVM, _ Instruction, _ CodeObject, _ interface{}) *string {
		vm.AdvancePC()
		return &text
	})
	machine.RegisterOpcode(0x02, func(vm *GenericVM, _ Instruction, _ CodeObject) *string {
		vm.AdvancePC()
		return &text
	})
	machine.ExecuteWithContext(CodeObject{Instructions: []Instruction{ins(0x01), ins(0x02)}}, nil)
	if fmt.Sprint(machine.Output) != "[out out]" {
		t.Errorf("output %v", machine.Output)
	}
	if (ins(0x01).String() == ins(0x01, 2).String()) || ins(0x01).String() == "" {
		t.Error("instruction text")
	}
	defer func() {
		if recover() == nil {
			t.Error("no panic")
		}
	}()
	machine.SetFrozen(true)
	machine.RegisterContextOpcode(0x03, nil)
}

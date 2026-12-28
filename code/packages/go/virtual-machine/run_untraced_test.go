package virtualmachine

import "testing"

func TestRunUntracedExecutesLikeExecute(t *testing.T) {
	v := NewGenericVM()
	v.RegisterOpcode(OpLoadConst, func(v *GenericVM, i Instruction, c CodeObject) *string {
		v.Push(c.Constants[i.Operand.(int)])
		v.AdvancePC()
		return nil
	})
	v.RegisterOpcode(OpPop, func(v *GenericVM, _ Instruction, _ CodeObject) *string {
		out := v.Pop().(string)
		v.AdvancePC()
		return &out
	})
	code := CodeObject{
		Instructions: []Instruction{{Opcode: OpLoadConst, Operand: 0}, {Opcode: OpPop}},
		Constants:    []interface{}{"a"},
	}
	v.RunUntraced(code)
	if len(v.Output) != 1 || v.Output[0] != "a" || v.PC != 2 {
		t.Fatalf("output %v at pc %d", v.Output, v.PC)
	}
	defer func() {
		if recover() == nil {
			t.Fatal("an unknown opcode must panic")
		}
	}()
	v.PC = 0
	v.RunUntraced(CodeObject{Instructions: []Instruction{{Opcode: 0x7f}}})
}

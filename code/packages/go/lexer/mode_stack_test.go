package lexer

// The persistent group stack (mode_stack.go): it must behave exactly like the
// slice it replaced, never change a node once built, share every node a copy
// can share, and allocate nothing for the commonest F10 switch (set-mode at
// depth 1).

import (
	"reflect"
	"testing"
)

func TestModeStackBehavesLikeTheSlice(t *testing.T) {
	c := compileSrc(t, "A = \"a\"\ngroup x:\n  B = \"b\"\ngroup y:\n  C = \"c\"\n")
	l := c.NewLexer("")
	check := func(want ...string) {
		t.Helper()
		if got := modeNames(l.modes); !reflect.DeepEqual(got, want) {
			t.Fatalf("stack %v, want %v", got, want)
		}
		if l.modes.depth != len(want) || l.modes.table != c.table(want[len(want)-1]) {
			t.Fatalf("depth %d or table of %q is wrong", l.modes.depth, want[len(want)-1])
		}
	}
	check("default")
	l.popMode() // the floor is never popped
	check("default")
	l.pushMode("x")
	l.pushMode("y")
	check("default", "x", "y")
	l.setMode("x", nil)
	check("default", "x", "x")
	l.popMode()
	l.popMode()
	check("default")
	l.setMode("y", nil)
	check("y")
	l.pushMode("undefined") // falls back to the default table, as before
	if l.modes.mode != "undefined" || l.modes.table != c.table("default") {
		t.Fatalf("undefined group: %+v", *l.modes)
	}
}

func TestModeStackSharesNodesAndNeverChangesThem(t *testing.T) {
	c := compileSrc(t, "A = \"a\"\ngroup x:\n  B = \"b\"\ngroup y:\n  C = \"c\"\n")
	l := c.NewLexer("")
	l.pushMode("x")
	l.pushMode("y")
	saved := l.modes
	savedNode, belowNode := *saved, *saved.below

	l.setMode("x", nil) // above depth 1: one new node over the shared rest
	if l.modes == saved || l.modes.below != saved.below {
		t.Fatal("set-mode above depth 1 must build one node and share the rest")
	}
	before := l.modes
	l.setMode("x", nil) // already active: nothing changes
	if l.modes != before {
		t.Fatal("setting the active mode again must not build a node")
	}
	l.popMode()
	l.pushMode("x")
	if *saved != savedNode || *saved.below != belowNode {
		t.Fatal("a node changed after it was built")
	}
}

func TestModeStackRootsAreSharedAndAllocationFree(t *testing.T) {
	c := compileSrc(t, "A = \"a\"\nB = \"b\"\ngroup x:\n  B = \"b\"\n"+
		"transitions:\n  on A -> set-mode x\n  on B in x -> set-mode default\n")
	l1, l2 := c.NewLexer("abab"), c.NewLexer("ab")
	if l1.modes != l2.modes || l1.modes != c.roots["default"] {
		t.Fatal("fresh lexers must start on the shared start root")
	}
	if c.actionRoots[0][0] != c.roots["x"] || c.actionRoots[1][0] != c.roots["default"] {
		t.Fatal("set-mode actions must point at the shared roots")
	}
	allocs := testing.AllocsPerRun(100, func() {
		l := c.NewLexer("abababab")
		l.modes = c.startNode()
		l.applyTransitions(Token{TypeName: "A", Value: "a"})
		l.applyTransitions(Token{TypeName: "B", Value: "b"})
		l.applyTransitions(Token{TypeName: "A", Value: "a"})
	})
	// One allocation: the GrammarLexer itself. The switches cost nothing.
	if allocs > 1 {
		t.Fatalf("%v allocations for three depth-1 set-mode switches", allocs)
	}

	// A Compiled built by hand (no roots) still works, allocating instead.
	bare := &Compiled{}
	if n := bare.startNode(); n.mode != "" || n.depth != 1 {
		t.Fatalf("bare start node %+v", *n)
	}
	bl := &GrammarLexer{c: bare, modes: bare.rootNode("default")}
	bl.setMode("z", nil)
	if bl.modes.mode != "z" || bl.modes.depth != 1 {
		t.Fatalf("bare set-mode: %+v", *bl.modes)
	}
}

package lexer

// mode_stack.go — the group (mode) stack as a persistent linked list (F12)
// =======================================================================
//
// The lexer's group stack says which pattern group is active. F04 callbacks
// and F10 transitions push, pop and replace its top. F12 adds a new demand:
// a parser that may re-read the input keeps a snapshot of the lexer before
// every token (see grammar_lexer_f12.go), and a snapshot has to remember the
// whole stack.
//
// With a slice, every snapshot would copy the stack: t snapshots at nesting
// depth d cost t × d memory. The first Rust port measured 322 MB from 20 KB of
// nested input. So the stack is *persistent*: a node, once built, never
// changes. A push puts a new node on top that points at the old top; a pop
// just moves the top pointer down; replacing the top (F10 set-mode) builds
// one new node that shares everything below. Copying the stack copies one
// pointer:
//
//	s1 = [a, b]        s1 ──▶ b ──▶ a
//	s2 := s1           s2 ──┘                (O(1): shares every node)
//	s2 = push(s2, c)   s2 ──▶ c ──▶ b ──▶ a
//	s1 = pop(s1)       s1 ──────────────▶ a
//
// Go's garbage collector frees a node once no stack and no snapshot reaches
// it, and it marks iteratively, so even a million-node list needs no special
// teardown (Rust's Rc list did: its recursive Drop overflowed the stack).
//
// Two refinements keep Tokenize as fast as the slice it replaces:
//
//   - Each node carries the dispatch table of its group, resolved when the
//     node is built. Reading the active table is a field load, where the
//     slice version looked the group name up in a map on every token.
//   - Bottom nodes ("roots": one group, nothing below) are built once per
//     Compiled grammar and shared by every lexer. F10 grammars such as
//     es2025 and strace switch modes with set-mode at depth 1 on almost every
//     token; with shared roots that switch is a pointer assignment, not an
//     allocation. Only pushes, and set-mode above depth 1, allocate.
//
// Roots are never written after Compile returns, so sharing them between
// goroutines is safe; so is sharing any node, since no node is ever written
// after it is built.

// modeNode is one immutable cell of the group stack.
type modeNode struct {
	// mode is the group's name, as the grammar spells it.
	mode string
	// table is the group's dispatch table: c.table(mode), resolved once.
	table *ruleTable
	// below is the rest of the stack; nil for the bottom node.
	below *modeNode
	// depth counts the nodes from here down, this one included (>= 1).
	depth int
}

// buildModeRoots fills c.roots with one shared bottom node per group the
// lexer can ever sit in at depth 1 (every group, the start mode and every
// set-mode target), and c.actionRoots with the root each set-mode action
// installs, so applyTransitions never needs a map lookup. Called once, by
// Compile, after the dispatch tables exist.
func (c *Compiled) buildModeRoots() {
	c.roots = make(map[string]*modeNode, len(c.tables)+1)
	add := func(name string) *modeNode {
		if n, ok := c.roots[name]; ok {
			return n
		}
		n := &modeNode{mode: name, table: c.table(name), depth: 1}
		c.roots[name] = n
		return n
	}
	for name := range c.tables {
		add(name)
	}
	c.startRoot = add(c.startMode)
	c.actionRoots = make([][]*modeNode, len(c.transitions))
	for i, rule := range c.transitions {
		c.actionRoots[i] = make([]*modeNode, len(rule.Actions))
		for j, action := range rule.Actions {
			if action.Kind == "set_mode" {
				c.actionRoots[i][j] = add(action.Target)
			}
		}
	}
}

// startNode returns the bottom node a fresh lexer starts with: the start
// mode's shared root, without a map lookup.
func (c *Compiled) startNode() *modeNode {
	if c.startRoot != nil {
		return c.startRoot
	}
	return c.rootNode(c.startMode)
}

// rootNode returns the shared bottom node for a group, or a fresh one when
// the grammar was not built by Compile (some white-box tests build a bare
// Compiled by hand).
func (c *Compiled) rootNode(name string) *modeNode {
	if n := c.roots[name]; n != nil {
		return n
	}
	return &modeNode{mode: name, table: c.table(name), depth: 1}
}

// pushMode makes group name the active group, above the current one.
func (l *GrammarLexer) pushMode(name string) {
	l.modes = &modeNode{mode: name, table: l.c.table(name), below: l.modes, depth: l.modes.depth + 1}
}

// popMode returns to the group below the active one. The bottom group is the
// floor of the stack and is never popped, so unbalanced pops are harmless.
func (l *GrammarLexer) popMode() {
	if l.modes.depth > 1 {
		l.modes = l.modes.below
	}
}

// setMode replaces the active group with name (F10 set-mode, a flat toggle).
// root, when not nil, is the shared bottom node for name (see
// buildModeRoots); it is used when the stack is one group deep.
//
//	stack before      set-mode x      stack after
//	[a]               root: [x]       the shared root, no allocation
//	[a, b]            new top         [a, x]: one new node over a
//	[a, x]            same group      unchanged, no allocation
func (l *GrammarLexer) setMode(name string, root *modeNode) {
	top := l.modes
	if top.mode == name {
		return
	}
	if top.below == nil {
		if root == nil {
			root = l.c.rootNode(name)
		}
		l.modes = root
		return
	}
	l.modes = &modeNode{mode: name, table: l.c.table(name), below: top.below, depth: top.depth}
}

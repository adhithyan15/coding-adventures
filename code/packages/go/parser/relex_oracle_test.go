package parser

// Random re-reading, checked against two oracles (F12 phase 2)
// ============================================================
//
// The precise memo invalidation (buckets by maxExamined, the stash put back
// on undo) is the subtle part of the lazy parser: keep one entry too many
// and a result computed from replaced tokens leaks into the tree. Two
// oracles catch that on random grammars and inputs that re-read a lot:
//
//  1. CONSERVATIVE MEMO. With relexConservativeMemo set, every re-read and
//     every undo drops all finished memo entries and restores none. That is
//     sound whatever the bookkeeping, since a memo is only a cache, so the
//     tree must be the same either way. (Errors may word their "expected"
//     lists differently, because a memo hit does not record failures again,
//     so for errors only "both fail" is compared.) The premise is that an
//     entry is a function of the tokens alone. Indirect left recursion
//     breaks it: an entry for b built inside a's growth (a = b X, b = a B)
//     saw a's in-progress seed, so it depends on WHEN it was computed too,
//     for the token-slice engine as much as here. Random grammars with
//     indirect left recursion can therefore differ between the two memos
//     without any stale entry (seed lifetimes differ, both trees derive);
//     grammar 5 below has it, and its two results agree on the inputs tested.
//  2. THE SOURCE ITSELF. A successful parse consumed every token up to EOF,
//     so its leaves, in order, must spell the source without its spaces,
//     at strictly increasing columns. A tree mixing tokens from two
//     readings of the stream cannot.
//  3. THE GRAMMAR. Every node's children must be derivable from its rule's
//     body (lookaheads taken as zero-width, PEG ordering ignored). The flat
//     tree refers to tokens by index, so a stale memo entry replayed over
//     re-read tokens shows up as a node whose children its rule cannot
//     produce: `w = NAME` with a SLASH child, say.
//
// The lexer is a tiny scripted one with a real ambiguity: by default `ab`
// is one token AB and `cc` one token CC; in mode m every letter is its own
// token, and `c` reads as X. The relex rules re-read AB as A (so B follows)
// and C or CC as X. For the left-recursion tests `z` is Z, or Q in mode m,
// and `v`, `w`, `x`, `y` are V, W, X, Y in both modes.

import (
	"errors"
	"fmt"
	"math/rand"
	"strings"
	"testing"

	grammartools "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
)

// charLexer is the scripted lexer: state is the byte offset.
type charLexer struct {
	src string
	pos int
}

func (l *charLexer) Snapshot() (int, error) { return l.pos, nil }
func (l *charLexer) Claim() bool            { return true }
func (l *charLexer) Restore(s int) error    { l.pos = s; return nil }
func (l *charLexer) Offset() int            { return l.pos }

func (l *charLexer) NextTokenInMode(mode string) (lexer.Token, error) {
	if mode != "" && mode != "m" {
		return lexer.Token{}, fmt.Errorf("unknown mode %q", mode)
	}
	for l.pos < len(l.src) && l.src[l.pos] == ' ' {
		l.pos++
	}
	col := l.pos + 1
	if l.pos >= len(l.src) {
		return lexer.Token{Type: lexer.TokenEOF, TypeName: "EOF", Line: 1, Column: col}, nil
	}
	emit := func(name string, n int) (lexer.Token, error) {
		v := l.src[l.pos : l.pos+n]
		l.pos += n
		return lexer.Token{TypeName: name, Value: v, Line: 1, Column: col}, nil
	}
	rest := l.src[l.pos:]
	if mode == "" {
		switch {
		case strings.HasPrefix(rest, "ab"):
			return emit("AB", 2)
		case strings.HasPrefix(rest, "cc"):
			return emit("CC", 2)
		}
	}
	switch rest[0] {
	case 'a':
		return emit("A", 1)
	case 'b':
		return emit("B", 1)
	case 'c':
		if mode == "m" {
			return emit("X", 1)
		}
		return emit("C", 1)
	case 'z':
		if mode == "m" {
			return emit("Q", 1)
		}
		return emit("Z", 1)
	case 'v', 'w', 'x', 'y':
		return emit(strings.ToUpper(rest[:1]), 1)
	}
	tok, err := emit(lexer.LexErrorTypeName, 1)
	tok.Type = lexer.TokenLexError
	return tok, err
}

const oracleRelex = "relex:\n  A from AB in mode m\n  X from C | CC in mode m\n"

var oracleGrammars = []string{
	"s = { t } ;\nt = A B C | AB X | A X | CC | X X | A B ;",
	"e = e A B | e X | AB | A | C ;",
	"s = { i } ;\ni = & ( A B ) AB | ! ( X ) C | A | B | X | CC ;",
	"s = { A // X } [ B ] { CC } ;",
	"s = a ;\na = b X | A ;\nb = a B | a C | AB ;",
	"s = x y z ;\nx = [ A ] ;\ny = { X } ;\nz = x B x | x CC | x ;",
	`s = { "a" | "c" X | n } ;` + "\n" + `n = A B n | AB ;`,
	"s = { p } ;\np = q B | q X | q ;\nq = A | AB | C ;",
	"s = { e } ;\ne = e X e | A B | AB | CC ;",
	"s = { w } ;\nw = & ( A ) A B | & ( X ) X | AB | B | C | CC ;",
	"s = { A B } { X } [ AB ] ;",
	"s = { l } ;\nl = { X // A }+ B | CC | AB ;",
	// Rules called past the re-readable token by several alternatives, so
	// an entry memoized from one reading is looked up under the other.
	"s = { t } ;\nt = AB u C | A B u X | A u | u ;\nu = B | C | X | CC | AB | A B ;",
	"s = { t } ;\nt = C v A | X v B | CC v | v ;\nv = A | B | AB | X X | X ;",
	"s = t ;\nt = A AB w | A A w | AB w | w ;\nw = B w | X w | C | B | A ;",
	"s = { t } ;\nt = AB y | A y ;\ny = B C y | B X | C | X | CC | A ;",
}

func randomOracleSource(rng *rand.Rand) string {
	n := rng.Intn(14)
	var b strings.Builder
	for i := 0; i < n; i++ {
		switch r := rng.Intn(20); {
		case r < 6:
			b.WriteByte('a')
		case r < 11:
			b.WriteByte('b')
		case r < 17:
			b.WriteByte('c')
		case r < 19:
			b.WriteByte(' ')
		default:
			b.WriteByte('d') // does not lex
		}
	}
	return b.String()
}

// spellsSource is oracle 2.
func spellsSource(ast *ASTNode, src string) error {
	var got strings.Builder
	last := 0
	var walk func(*ASTNode) error
	walk = func(n *ASTNode) error {
		for _, ch := range n.Children {
			switch c := ch.(type) {
			case *ASTNode:
				if err := walk(c); err != nil {
					return err
				}
			case lexer.Token:
				if c.TypeName == "EOF" {
					continue
				}
				if c.Column <= last {
					return fmt.Errorf("token %s:%q at column %d after column %d", c.TypeName, c.Value, c.Column, last)
				}
				last = c.Column
				got.WriteString(c.Value)
			}
		}
		return nil
	}
	if err := walk(ast); err != nil {
		return err
	}
	if want := strings.ReplaceAll(src, " ", ""); got.String() != want {
		return fmt.Errorf("leaves spell %q, source is %q", got.String(), want)
	}
	return nil
}

func lazyCharParse(pg string, src string, conservative bool) (*ASTNode, RelexStats, error) {
	old := relexConservativeMemo
	relexConservativeMemo = conservative
	defer func() { relexConservativeMemo = old }()
	g, err := parseGrammarText(pg)
	if err != nil {
		return nil, RelexStats{}, err
	}
	p := NewGrammarParserWithLexer[int](&charLexer{src: src}, g, Options{})
	ast, err := p.Parse()
	return ast, p.RelexStats(), err
}

func TestRelexRandomReReadingAgreesWithBothOracles(t *testing.T) {
	n := 1500
	if testing.Short() {
		n = 150
	}
	rng := rand.New(rand.NewSource(2026))
	var parsed, reread, stashed int
	for gi, g := range oracleGrammars {
		pg := oracleRelex + g
		for it := 0; it < n; it++ {
			src := randomOracleSource(rng)
			ast, st, err := lazyCharParse(pg, src, false)
			cAST, _, cErr := lazyCharParse(pg, src, true)
			if cErr != nil && (errors.Is(cErr, ErrRelexLimit) || errors.Is(cErr, ErrRelexBudget)) {
				continue // the conservative run re-did more than the cap allows
			}
			if (err == nil) != (cErr == nil) {
				t.Fatalf("grammar %d on %q: precise %v, conservative %v", gi, src, err, cErr)
			}
			if err != nil {
				continue
			}
			if p, c := diffOutcome(ast, nil), diffOutcome(cAST, nil); p != c {
				t.Fatalf("grammar %d on %q: trees differ\n precise      %v\n conservative %v", gi, src, leaves(ast), leaves(cAST))
			}
			if err := spellsSource(ast, src); err != nil {
				t.Fatalf("grammar %d on %q: %v (leaves %v)", gi, src, err, leaves(ast))
			}
			g, _ := parseGrammarText(pg)
			if err := derivable(g, ast); err != nil {
				t.Fatalf("grammar %d on %q: %v", gi, src, err)
			}
			parsed++
			if st.Attempts > 0 {
				reread++
			}
			if st.Attempts > 1 {
				stashed++
			}
		}
	}
	t.Logf("%d successful parses, %d with re-reads, %d with more than one", parsed, reread, stashed)
	if reread < n/3 {
		t.Fatalf("only %d parses re-read anything", reread)
	}
}

func TestRelexOracleControls(t *testing.T) {
	// The oracles can fail: a tree with a token from another reading, or a
	// gap, is caught by spellsSource ...
	bad := &ASTNode{RuleName: "s", Children: []interface{}{
		lexer.Token{TypeName: "AB", Value: "ab", Column: 1},
		lexer.Token{TypeName: "B", Value: "b", Column: 2},
	}}
	if spellsSource(bad, "ab") == nil {
		t.Fatal("overlapping tokens passed")
	}
	if spellsSource(&ASTNode{RuleName: "s"}, "ab") == nil {
		t.Fatal("a missing token passed")
	}
	// ... and a node its rule cannot produce by derivable.
	g, err := parseGrammarText("s = w { w } ;\nw = A | B ;")
	if err != nil {
		t.Fatal(err)
	}
	wrong := &ASTNode{RuleName: "s", Children: []interface{}{
		&ASTNode{RuleName: "w", Children: []interface{}{lexer.Token{TypeName: "AB", Value: "ab"}}},
	}}
	if derivable(g, wrong) == nil {
		t.Fatal("w with an AB child passed")
	}
	right := &ASTNode{RuleName: "s", Children: []interface{}{
		&ASTNode{RuleName: "w", Children: []interface{}{lexer.Token{TypeName: "A", Value: "a"}}},
		&ASTNode{RuleName: "w", Children: []interface{}{lexer.Token{TypeName: "B", Value: "b"}}},
	}}
	if err := derivable(g, right); err != nil {
		t.Fatal(err)
	}
	// ... and the char lexer really is ambiguous: without the relex rules
	// these inputs fail, with them they parse.
	for _, tc := range []struct{ g, src string }{
		{"s = A B C ;", "abc"},
		{"s = AB X ;", "abc"},
		{"s = A X X ;", "acc"},
	} {
		if _, _, err := lazyCharParse(tc.g, tc.src, false); err == nil {
			t.Errorf("%s on %q parsed without relex rules", tc.g, tc.src)
		}
		ast, _, err := lazyCharParse(oracleRelex+tc.g, tc.src, false)
		if err != nil {
			t.Errorf("%s on %q: %v", tc.g, tc.src, err)
			continue
		}
		if err := spellsSource(ast, tc.src); err != nil {
			t.Error(err)
		}
	}
	if _, err := (&charLexer{}).NextTokenInMode("zz"); err == nil {
		t.Fatal("an unknown mode was accepted")
	}
}

// parseGrammarText parses a .grammar text (one rule per line, as written
// above).
func parseGrammarText(text string) (*grammartools.ParserGrammar, error) {
	return grammartools.ParseParserGrammar(text)
}

// derivable is oracle 3: every node of the tree has children its rule's body
// can produce.
func derivable(pg *grammartools.ParserGrammar, root *ASTNode) error {
	bodies := map[string]grammartools.GrammarElement{}
	for _, r := range pg.Rules {
		bodies[r.Name] = r.Body
	}
	stack := []*ASTNode{root}
	for len(stack) > 0 {
		n := stack[len(stack)-1]
		stack = stack[:len(stack)-1]
		body, ok := bodies[n.RuleName]
		if !ok {
			return fmt.Errorf("node for unknown rule %q", n.RuleName)
		}
		ends := derive(body, n.Children, 0)
		if !ends[len(n.Children)] {
			var kids []string
			for _, ch := range n.Children {
				switch c := ch.(type) {
				case *ASTNode:
					kids = append(kids, c.RuleName)
				case lexer.Token:
					kids = append(kids, tokenTypeName(c)+":"+c.Value)
				}
			}
			return fmt.Errorf("rule %s cannot produce children %v", n.RuleName, kids)
		}
		for _, ch := range n.Children {
			if c, ok := ch.(*ASTNode); ok {
				stack = append(stack, c)
			}
		}
	}
	return nil
}

// derive returns the set of child indexes element el can end at, starting
// at child i.
func derive(el grammartools.GrammarElement, kids []interface{}, i int) map[int]bool {
	one := func(ok bool) map[int]bool {
		if ok {
			return map[int]bool{i + 1: true}
		}
		return map[int]bool{}
	}
	tokenAt := func() (lexer.Token, bool) {
		if i < len(kids) {
			t, ok := kids[i].(lexer.Token)
			return t, ok && !isLexError(&t)
		}
		return lexer.Token{}, false
	}
	// closure repeats el from every position in from, to a fixpoint.
	closure := func(el grammartools.GrammarElement, from map[int]bool) map[int]bool {
		out := map[int]bool{}
		todo := []int{}
		for p := range from {
			out[p] = true
			todo = append(todo, p)
		}
		for len(todo) > 0 {
			p := todo[len(todo)-1]
			todo = todo[:len(todo)-1]
			for q := range derive(el, kids, p) {
				if !out[q] {
					out[q] = true
					todo = append(todo, q)
				}
			}
		}
		return out
	}
	switch e := el.(type) {
	case grammartools.Sequence:
		cur := map[int]bool{i: true}
		for _, sub := range e.Elements {
			next := map[int]bool{}
			for p := range cur {
				for q := range derive(sub, kids, p) {
					next[q] = true
				}
			}
			cur = next
		}
		return cur
	case grammartools.Alternation:
		out := map[int]bool{}
		for _, c := range e.Choices {
			for q := range derive(c, kids, i) {
				out[q] = true
			}
		}
		return out
	case grammartools.Repetition:
		return closure(e.Element, map[int]bool{i: true})
	case grammartools.OneOrMoreRepetition:
		return closure(e.Element, derive(e.Element, kids, i))
	case grammartools.Optional:
		out := derive(e.Element, kids, i)
		out[i] = true
		return out
	case grammartools.Group:
		return derive(e.Element, kids, i)
	case grammartools.PositiveLookahead, grammartools.NegativeLookahead:
		return map[int]bool{i: true}
	case grammartools.SeparatedRepetition:
		first := derive(e.Element, kids, i)
		pair := grammartools.Sequence{Elements: []grammartools.GrammarElement{e.Separator, e.Element}}
		out := closure(pair, first)
		if !e.AtLeastOne {
			out[i] = true
		}
		return out
	case grammartools.RuleReference:
		if e.IsToken {
			t, ok := tokenAt()
			return one(ok && tokenTypeName(t) == e.Name)
		}
		if i < len(kids) {
			c, ok := kids[i].(*ASTNode)
			return one(ok && c.RuleName == e.Name)
		}
		return one(false)
	case grammartools.Literal:
		t, ok := tokenAt()
		return one(ok && t.Value == e.Value)
	}
	return map[int]bool{}
}

// A memo hit must raise the caller's "how far did I look" mark to the hit
// entry's own mark. Source "aab c" reads A AB C. The lookahead `& q`
// memoizes q at 0, which looked at index 1 (for the literal "a", which
// never re-reads) before settling for A alone. r = q at 0 is then a memo
// HIT: r itself looked at nothing past index 0, but its result depends on
// index 1 through q. The first growth of the left-recursive e re-reads AB
// as A B, which invalidates every entry that looked at index 1 or later.
// If the hit did not raise r's mark, r's entry (A alone) would survive and
// be replayed in the second growth, where q is now A "a" B; then `r C`
// cannot match and the parse stops short of C.
func TestRelexAMemoHitRaisesTheCallersExaminedMark(t *testing.T) {
	pg := oracleRelex + `s = e ;
e = & q r C | e A B | A ;
q = A "a" B | A ;
r = q ;`
	src := "aab c"
	ast, st, err := lazyCharParse(pg, src, false)
	if err != nil {
		t.Fatalf("precise memo: %v", err)
	}
	cAST, _, cErr := lazyCharParse(pg, src, true)
	if cErr != nil {
		t.Fatalf("conservative memo: %v", cErr)
	}
	if p, c := diffOutcome(ast, nil), diffOutcome(cAST, nil); p != c {
		t.Fatalf("trees differ\n precise      %v\n conservative %v", leaves(ast), leaves(cAST))
	}
	if got := fmt.Sprint(leaves(ast)); got != "[A:a A:a B:b C:c]" {
		t.Fatalf("leaves %s", got)
	}
	if st.Attempts != 1 {
		t.Fatalf("expected one re-read, stats %+v", st)
	}
}

// A hit on the seed of a left-recursive rule that is still growing depends
// on the tokens the seed looked at (security review of the Go port). Here b
// is first computed inside a's growth, as a hit on a's seed Y Z. The start
// rule r later re-reads that Z as Q (through s = Y Q) and, growing, replays
// b at 0. Filed with a mark of its own start, b survived the re-read and was
// replayed as a(Y, Q), which a cannot derive (a is `... X` or `Y Z`), and
// the parse accepted "yzw". The seed's mark makes the re-read take b; b is
// recomputed, fails, and so does the parse, as with the conservative memo.
func TestRelexAHitOnAGrowingSeedIsInvalidatedByAReReadInsideIt(t *testing.T) {
	pg := "relex:\n  Q from Z in mode m\n" + `r = & ( r ) b W | s ;
s = a V | Y Q ;
a = & ( a ) b X | Y Z ;
b = a ;`
	g, err := parseGrammarText(pg)
	if err != nil {
		t.Fatal(err)
	}
	ast, st, err := lazyCharParse(pg, "yzw", false)
	if err == nil {
		t.Fatalf("accepted %v (derivable: %v)", leaves(ast), derivable(g, ast))
	}
	if !strings.Contains(err.Error(), `Unexpected token: "w"`) {
		t.Fatalf("error %v", err)
	}
	if st.Attempts != 1 {
		t.Fatalf("expected one re-read, stats %+v", st)
	}
	if _, _, cErr := lazyCharParse(pg, "yzw", true); cErr == nil || cErr.Error() != err.Error() {
		t.Fatalf("conservative memo: %v, precise: %v", cErr, err)
	}
	// The same grammar still parses what it derives: "yzv" as a V, and
	// "yz" as Y Q, re-reading Z.
	for _, src := range []string{"yzv", "yz"} {
		ast, _, err := lazyCharParse(pg, src, false)
		if err != nil {
			t.Fatalf("%q: %v", src, err)
		}
		if err := derivable(g, ast); err != nil {
			t.Fatalf("%q: %v", src, err)
		}
		if err := spellsSource(ast, src); err != nil {
			t.Fatalf("%q: %v", src, err)
		}
	}
}

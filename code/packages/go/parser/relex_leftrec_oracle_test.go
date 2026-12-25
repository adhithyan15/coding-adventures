package parser

// Random re-reading through indirect left recursion
// =================================================
//
// The conservative-memo oracle of relex_oracle_test.go assumes a memo entry
// is a function of the tokens alone. Indirect left recursion breaks that: an
// entry built inside a growing rule may have hit the rule's seed, so it also
// depends on when it was computed (the token-slice engine works the same
// way). The other two oracles still hold, and they are the ones that matter
// for safety: a successful parse must spell the source (oracle 2) and every
// node must be derivable from its rule (oracle 3). A stale entry replayed
// over re-read tokens breaks oracle 3, as the seed-mark regression test
// shows; this test looks for such trees at random.
//
// The grammars are random, with three rules that call one another first,
// so the left recursion is mostly indirect, and lookaheads `& ( x )` that
// gate a first call, which makes a growing rule's body call other rules at
// its own start before deciding anything.

import (
	"math/rand"
	"strings"
	"testing"
)

const leftRecRelex = oracleRelex + "  Q from Z in mode m\n"

// randomLeftRecGrammar returns a grammar over the rules s (the start), a, b
// and c, shaped like the seed-mark regression: alternatives that gate a call
// to another rule with a lookahead on their own rule (`& ( a ) b X`, left
// recursion through b), plain calls to another rule first, and token
// sequences, among them some that read a Z and some that need it re-read
// as a Q.
func randomLeftRecGrammar(rng *rand.Rand) string {
	toks := []string{"Y", "Z", "Q", "W", "X", "V"}
	rules := []string{"s", "a", "b", "c"}
	tok := func() string { return toks[rng.Intn(len(toks))] }
	other := func(self string) string {
		for {
			if r := rules[1+rng.Intn(3)]; r != self {
				return r
			}
		}
	}
	tail := func() string {
		var parts []string
		for n := rng.Intn(2); n >= 0; n-- {
			parts = append(parts, tok())
		}
		return strings.Join(parts, " ")
	}
	rule := func(name string) string {
		var alts []string
		for n := 1 + rng.Intn(3); n > 0; n-- {
			switch rng.Intn(5) {
			case 0, 1: // left recursion through another rule, gated
				alts = append(alts, "& ( "+name+" ) "+other(name)+" "+tail())
			case 2: // a call to another rule first
				alts = append(alts, other(name)+" "+tail())
			case 3: // a call alone
				alts = append(alts, other(name))
			default:
				alts = append(alts, tail())
			}
		}
		alts = append(alts, "Y "+tail()) // a base case
		return name + " = " + strings.Join(alts, " | ") + " ;"
	}
	return rule("s") + "\n" + rule("a") + "\n" + rule("b") + "\n" + rule("c")
}

// randomLeftRecSource draws a short source starting with y (every base case
// does), over letters that lex to the grammar's tokens.
func randomLeftRecSource(rng *rand.Rand) string {
	const letters = "yzzwxv"
	n := rng.Intn(5)
	b := []byte{'y'}
	for i := 0; i < n; i++ {
		b = append(b, letters[rng.Intn(len(letters))])
	}
	return string(b)
}

func TestRelexIndirectLeftRecursionKeepsEveryTreeDerivable(t *testing.T) {
	grammars, inputs := 3000, 30
	if testing.Short() {
		grammars = 300
	}
	rng := rand.New(rand.NewSource(21952))
	var parsed, reread int
	for gi := 0; gi < grammars; gi++ {
		pg := leftRecRelex + randomLeftRecGrammar(rng)
		g, err := parseGrammarText(pg)
		if err != nil {
			t.Fatalf("generated grammar does not parse: %v\n%s", err, pg)
		}
		for k := 0; k < inputs; k++ {
			src := randomLeftRecSource(rng)
			ast, st, err := lazyCharParse(pg, src, false)
			if err != nil {
				continue
			}
			if err := spellsSource(ast, src); err != nil {
				t.Fatalf("%s\non %q: %v (leaves %v)", pg, src, err, leaves(ast))
			}
			if err := derivable(g, ast); err != nil {
				t.Fatalf("%s\non %q: %v (leaves %v)", pg, src, err, leaves(ast))
			}
			parsed++
			if st.Attempts > 0 {
				reread++
			}
		}
	}
	t.Logf("%d successful parses, %d with re-reads", parsed, reread)
	if reread < grammars/10 {
		t.Fatalf("only %d parses re-read anything", reread)
	}
}

// A growing rule's seed must not be used after the growth attempt in
// progress re-read a token the seed looked at (see staleSeed). c's seed is
// Y Z; growing c calls b, whose seed Y Q re-reads that Z; growing b then
// hits c's seed, which would put c(Y, Q) in the tree.
func TestRelexAStaleSeedIsNotReplayedOverItsReReadTokens(t *testing.T) {
	pg := leftRecRelex + `s = c ;
c = & ( c ) b Z | Y Z ;
b = & ( b ) c Q Q | Y Q ;`
	g, err := parseGrammarText(pg)
	if err != nil {
		t.Fatal(err)
	}
	for _, src := range []string{"yzzzz", "yzzz", "yz", "yzz"} {
		ast, _, err := lazyCharParse(pg, src, false)
		if err != nil {
			continue // failing is allowed; a wrong tree is not
		}
		if err := derivable(g, ast); err != nil {
			t.Fatalf("%q: %v (leaves %v)", src, err, leaves(ast))
		}
		if err := spellsSource(ast, src); err != nil {
			t.Fatalf("%q: %v", src, err)
		}
	}
}

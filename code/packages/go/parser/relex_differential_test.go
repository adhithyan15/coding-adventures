package parser

// The lazy parser against the token-slice parser, over the repository's
// grammars (F12 phase 2)
// =========================================================================
//
// A parser built with NewGrammarParserWithLexer must parse EXACTLY like
// NewGrammarParser over the lexer's Tokenize output whenever nothing is
// re-read: the same tree (compared with canonDump, so positions, token
// values, lines, columns and the memo-hit sharing structure all count), or
// the same error, message and offending token alike. This test checks it
// over every .tokens/.grammar pair under code/grammars that the lexer's
// one-token-at-a-time API supports, on:
//
//   - the corpora shipped with the grammars (corpus/ directories, and the
//     strings inside <grammar>-*.json corpus files);
//   - this package's golden sources for JSON and TypeScript;
//   - "foreign" text: the grammar's own .grammar and .tokens files, which
//     the grammar mostly rejects somewhere in the middle;
//   - prefixes of all of those, so errors land at many positions;
//
// under the default options and two limits that fire mid-parse. Where
// Tokenize itself fails, the lazy parse must fail too (it may succeed only
// if it never needs the text that does not lex, which a parse to EOF
// always does).
//
// The token-slice path's own output is pinned separately, byte for byte, by
// the golden tests (golden_test.go, identity_golden_test.go), which this
// change leaves untouched.

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"math/rand"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"

	grammartools "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
)

// relexDiffOptions are the settings every source is parsed under.
var relexDiffOptions = []struct {
	name string
	o    Options
}{
	{"default", Options{}},
	{"depth14", Options{MaxDepth: 14}},
	{"memo700", Options{MaxMemoSlots: 700}},
}

// diffOutcome renders a parse result for comparison: a hash of the tree's
// canonical dump, or the error's kind, text and token.
func diffOutcome(ast *ASTNode, err error) string {
	if err != nil {
		var tok lexer.Token
		var ge *GrammarParseError
		if errors.As(err, &ge) {
			tok = ge.Tok
		}
		return fmt.Sprintf("ERR kind=%s %q tok=%s:%q:%d:%d", errKind(err), err.Error(), tok.TypeName, tok.Value, tok.Line, tok.Column)
	}
	if ast == nil {
		return "NIL-TREE-NO-ERROR"
	}
	h := sha256.New()
	nodes, toks := canonDump(h, ast)
	return fmt.Sprintf("ok nodes=%d tokens=%d %s", nodes, toks, hex.EncodeToString(h.Sum(nil)))
}

// jsonStrings collects the string values of a JSON document (at most max).
func jsonStrings(data []byte, max int) []string {
	var v any
	if json.Unmarshal(data, &v) != nil {
		return nil
	}
	var out []string
	var walk func(any)
	walk = func(v any) {
		if len(out) >= max {
			return
		}
		switch x := v.(type) {
		case string:
			if len(x) >= 3 {
				out = append(out, x)
			}
		case []any:
			for _, e := range x {
				walk(e)
			}
		case map[string]any:
			keys := make([]string, 0, len(x))
			for k := range x {
				keys = append(keys, k)
			}
			sort.Strings(keys)
			for _, k := range keys {
				walk(x[k])
			}
		}
	}
	walk(v)
	return out
}

type diffPair struct {
	dir, base string // code/grammars/<dir>/<base>.{tokens,grammar}
}

func repoGrammarPairs(t *testing.T, root string) []diffPair {
	var pairs []diffPair
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() || !strings.HasSuffix(path, ".grammar") {
			return err
		}
		base := strings.TrimSuffix(path, ".grammar")
		if _, err := os.Stat(base + ".tokens"); err == nil {
			rel, _ := filepath.Rel(root, filepath.Dir(path))
			pairs = append(pairs, diffPair{rel, filepath.Base(base)})
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	return pairs
}

// diffSources gathers the inputs for one grammar pair (see the file comment).
func diffSources(t *testing.T, root string, p diffPair) []string {
	dir := filepath.Join(root, p.dir)
	var srcs []string
	add := func(s string) {
		if len(s) > 64<<10 {
			s = s[:64<<10]
		}
		srcs = append(srcs, s)
	}
	// The pair's own text, as foreign input.
	for _, ext := range []string{".grammar", ".tokens"} {
		if b, err := os.ReadFile(filepath.Join(dir, p.base+ext)); err == nil {
			add(string(b[:min(len(b), 4096)]))
		}
	}
	// <base>-*.json corpus files: their string values.
	if files, _ := filepath.Glob(filepath.Join(dir, p.base+"-*.json")); len(files) > 0 {
		sort.Strings(files)
		for _, f := range files {
			b, _ := os.ReadFile(f)
			for _, s := range jsonStrings(b, 40) {
				add(s)
			}
		}
	}
	// corpus/ directories: every file (capped per pair).
	var corpus []string
	_ = filepath.WalkDir(filepath.Join(dir, "corpus"), func(path string, d fs.DirEntry, err error) error {
		if err == nil && !d.IsDir() {
			corpus = append(corpus, path)
		}
		return nil
	})
	sort.Strings(corpus)
	for i, f := range corpus {
		if i >= 40 {
			break
		}
		if b, err := os.ReadFile(f); err == nil {
			add(string(b))
		}
	}
	// This package's golden sources.
	prefix := map[string]string{"json": "json_", "typescript": "ts_"}[p.dir]
	if prefix != "" {
		_, golden := goldenSources(t, prefix)
		srcs = append(srcs, golden...)
	}
	// Prefixes, so errors land everywhere.
	n := len(srcs)
	for _, s := range srcs[:n] {
		if len(s) > 8 {
			add(s[:len(s)/3])
			add(s[:2*len(s)/3])
		}
	}
	return srcs
}

func TestRelexLazyParsesExactlyLikeTheTokenSliceOverRepoGrammars(t *testing.T) {
	if testing.Short() {
		t.Skip("walks every grammar in the repository")
	}
	root := grammarsDir(t)
	pairs := repoGrammarPairs(t, root)
	if len(pairs) == 0 {
		t.Skip("code/grammars not in this checkout")
	}
	var compared, lexFailures, accepted, skipped int
	var skippedWhy []string
	for _, p := range pairs {
		rel := filepath.Join(p.dir, p.base)
		tokText, err := os.ReadFile(filepath.Join(root, rel+".tokens"))
		if err != nil {
			t.Fatal(err)
		}
		tg, err := adaptTokenGrammar(string(tokText))
		if err != nil {
			skipped++
			skippedWhy = append(skippedWhy, rel+": tokens: "+err.Error())
			continue
		}
		lc, err := lexer.Compile(tg)
		if err != nil {
			skipped++
			skippedWhy = append(skippedWhy, rel+": lexer: "+err.Error())
			continue
		}
		if _, err := lc.NewLexer("").Snapshot(); err != nil {
			skipped++ // indentation/layout lexers need Tokenize (F12 phase 1)
			skippedWhy = append(skippedWhy, rel+": "+err.Error())
			continue
		}
		text, err := os.ReadFile(filepath.Join(root, rel+".grammar"))
		if err != nil {
			t.Fatal(err)
		}
		pg, err := grammartools.ParseParserGrammar(string(text))
		if err != nil {
			skipped++
			skippedWhy = append(skippedWhy, rel+": grammar: "+err.Error())
			continue
		}
		c, err := CompileGrammar(pg)
		if err != nil {
			skipped++
			skippedWhy = append(skippedWhy, rel+": compile: "+err.Error())
			continue
		}
		for i, src := range diffSources(t, root, p) {
			tokens, tokErr := lc.Tokenize(src)
			for _, lo := range relexDiffOptions {
				lazy := diffOutcome(NewGrammarParserWithLexer[lexer.LexerSnapshot](lc.NewLexer(src), pg, lo.o).Parse())
				if tokErr != nil {
					// The slice parser never runs; the lazy parse must fail.
					lexFailures++
					if !strings.HasPrefix(lazy, "ERR") {
						t.Errorf("%s source %d %s: Tokenize fails (%v) but the lazy parse succeeded", rel, i, lo.name, tokErr)
					}
					continue
				}
				slice := diffOutcome(c.Parse(tokens, lo.o))
				compared++
				if !strings.HasPrefix(slice, "ERR") {
					accepted++
				}
				if lazy != slice {
					t.Errorf("%s source %d (%d bytes) %s:\n lazy  %s\n slice %s", rel, i, len(src), lo.name, lazy, slice)
				}
			}
		}
	}
	t.Logf("%d grammar pairs (%d skipped), %d comparisons (%d accepted parses), %d sources that do not lex",
		len(pairs), skipped, compared, accepted, lexFailures)
	for _, why := range skippedWhy {
		t.Logf("skipped %s", why)
	}
	if compared < 1000 || accepted < 100 {
		t.Fatalf("too little coverage: %d comparisons, %d accepted", compared, accepted)
	}
}

// sliceLexer is a ResumableLexer over a fixed token list (EOF last): the
// lazy parser's view of a token slice, so the two can be compared on the
// synthetic grammars and random streams of differential_test.go.
type sliceLexer struct {
	toks []lexer.Token
	at   int
}

func (l *sliceLexer) Snapshot() (int, error) { return l.at, nil }
func (l *sliceLexer) Claim() bool            { return true }
func (l *sliceLexer) Restore(s int) error    { l.at = s; return nil }
func (l *sliceLexer) Offset() int            { return l.at }
func (l *sliceLexer) NextTokenInMode(string) (lexer.Token, error) {
	tok := l.toks[min(l.at, len(l.toks)-1)]
	if l.at < len(l.toks) {
		l.at++
	}
	return tok, nil
}

func TestRelexLazyParsesExactlyLikeTheTokenSliceOnRandomStreams(t *testing.T) {
	// The adversarial grammars of differential_test.go (left recursion
	// direct, indirect and through lookaheads, nullable rules, separated
	// repetitions, significant newlines, literals, undefined rules) on
	// random token streams, under the default options and two mid-parse
	// limits.
	n := 1000
	if testing.Short() {
		n = 100
	}
	rng := rand.New(rand.NewSource(12))
	for _, g := range diffGrammars {
		pg := mustGrammar(t, strings.ReplaceAll(g.src, " ; ", " ;\n"))
		c, err := CompileGrammar(pg)
		if err != nil {
			t.Fatal(err)
		}
		for it := 0; it < n; it++ {
			toks := diffTokens(rng, rng.Intn(14))
			for _, lo := range relexDiffOptions {
				slice := diffOutcome(c.Parse(toks, lo.o))
				lazy := diffOutcome(NewGrammarParserWithLexer[int](&sliceLexer{toks: toks}, pg, lo.o).Parse())
				if lazy != slice {
					var names []string
					for _, tk := range toks {
						names = append(names, tk.TypeName)
					}
					t.Fatalf("%s %s on %v:\n lazy  %s\n slice %s", g.name, lo.name, names, lazy, slice)
				}
			}
		}
	}
}

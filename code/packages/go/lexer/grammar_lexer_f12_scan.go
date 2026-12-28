package lexer

// grammar_lexer_f12_scan.go — the F12 scan cache
// ===============================================
//
// A pattern can read far past the text it finally matches. With
//
//	QS = /"[a-z]*"/
//	Q  = /"/
//
// the input `"aaaa…a!` makes QS read the whole run of `a`s looking for a
// closing quote, fail, and then Q matches one character. Tokenize does that
// once per position, so it costs what the source costs. The F12 parser does
// not: each time it re-reads a token in another mode, or undoes a re-read, it
// rewinds the lexer (Restore) and lexes the tokens after it again, and its
// token source can only charge what it can see, the characters a token
// consumed (one, here), not what the regular expression read. Re-lexing that
// `"` once per re-read attempt would make a parse quadratic while every limit
// the parser keeps saw almost nothing.
//
// So the incremental path remembers what a scan found. Which rule matches at
// a position, and how long the match is, depends only on
//
//   - the source text from that position on, which is fixed once the
//     pre-tokenize hooks have run (they run when the incremental API starts,
//     before the first scan), and
//   - the rule list tried: the dispatch table actually used, after the F12
//     mode override. A table is built once per group by Compile and never
//     changes, and every name resolves to one through Compiled.table, so the
//     table's pointer identifies exactly the patterns tried. A group name the
//     grammar does not define (a `push` to an undeclared mode) resolves to
//     the default table, so it shares default's entries: there is no name
//     that bypasses the cache. (The Rust port keys by group name and needed
//     reserved ids for undefined names; keying by the table makes that
//     impossible by construction.)
//
// So (byte position, table) is a complete key, and the value is "rule r, n
// bytes" or "nothing matched". Skip patterns get their own map keyed by
// position alone (an unterminated `/* …` skip pattern scans to the end of the
// input too). Everything that is cheap and stateful, keyword and
// reserved-word resolution, quote stripping, flags, bracket depths,
// transitions, still runs for every token, so a cached scan gives exactly the
// token a fresh one would.
//
//	position:   0   2   4             100006
//	text:       x   x   "aaaa…aaaa!   x
//	cache:      (0,default) -> X,1    (4,default) -> Q,1   <- scanned once
//
// Each (position, table) is scanned at most once however often the parser
// rewinds, so rewinding never repeats regex work. That is NOT a bound of one
// Tokenize's work per table: the parser peeks a mode at positions Tokenize
// would never scan in that mode, and the first scan at each is charged only
// for the characters its token consumed. A pattern in a re-read mode that
// reads to the end of the input and then fails therefore costs O(n) per
// attempt position, under every limit the parser keeps. That gap, a failed
// scan not charged for the bytes it examined, is shared with plain Tokenize
// and is tracked by spec F13 (issue #21944).
//
// Memory is one small entry per position and table lexed, O(tokens × modes).
// The cache is not part of a snapshot: it is a pure function of the source,
// so it stays valid across Restore. Tokenize never builds or consults it.

// scanKey names one scan: a byte position and the dispatch table tried there.
type scanKey struct {
	pos   int
	table *ruleTable
}

// scanHit is what a scan found: rule r matched n bytes, or r is nil when no
// rule matched. (n == 0 is a rule that matched the empty string, which the
// caller reports as an error, exactly as it would after a fresh scan.)
type scanHit struct {
	r *rule
	n int
}

// scanCache remembers every scan the incremental path ran.
type scanCache struct {
	tokens map[scanKey]scanHit
	skips  map[int]scanHit
	// runs counts the scans actually run (cache misses); see ScanCount.
	runs int
}

func newScanCache() *scanCache {
	return &scanCache{tokens: map[scanKey]scanHit{}, skips: map[int]scanHit{}}
}

// firstMatch scans table t at the start of remaining: the first rule (in
// grammar order) that matches, and its length, or a nil rule.
func firstMatch(t *ruleTable, remaining string) (*rule, int) {
	for _, r := range t.byByte[remaining[0]] {
		if n := r.matchLen(remaining); n >= 0 {
			return r, n
		}
	}
	return nil, -1
}

// token is the token scan of table t at l's cursor, from the cache when it
// was run before.
func (c *scanCache) token(l *GrammarLexer, t *ruleTable) (*rule, int) {
	key := scanKey{l.pos, t}
	if hit, ok := c.tokens[key]; ok {
		return hit.r, hit.n
	}
	c.runs++
	r, n := firstMatch(t, l.source[l.pos:])
	c.tokens[key] = scanHit{r, n}
	return r, n
}

// skip is the skip-pattern scan at l's cursor, from the cache when it was run
// before.
func (c *scanCache) skip(l *GrammarLexer) (*rule, int) {
	if hit, ok := c.skips[l.pos]; ok {
		return hit.r, hit.n
	}
	c.runs++
	r, n := firstMatch(l.c.skip, l.source[l.pos:])
	c.skips[l.pos] = scanHit{r, n}
	return r, n
}

// ScanCount is the number of pattern scans the F12 incremental API
// (NextTokenInMode) has actually run on this lexer: one per position and
// pattern list it lexed at, skip scans included, however often Restore
// rewound over them (see the scan cache in grammar_lexer_f12_scan.go). It is
// 0 for a lexer that only ran Tokenize, which never uses the cache.
//
// It is deterministic, so tests can assert that re-reading never rescans,
// where a timing assertion would be flaky.
func (l *GrammarLexer) ScanCount() int {
	if l.scans == nil {
		return 0
	}
	return l.scans.runs
}

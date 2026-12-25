package parser

// relex.go — F12: re-lexing on mismatch, inside the packrat engine
// =================================================================
//
// A parser built with NewGrammarParserWithLexer pulls tokens lazily from a
// lexer (token_source.go). When the grammar expects token T, finds U, and a
// relex rule says `T from U in mode M`, the parser reads that token again in
// mode M; if that gives a T the parse goes on, and the tokens after it are
// re-read as the parser reaches them (code/specs/F12-parser-driven-lexical-
// goals.md). Three pieces of bookkeeping keep that sound:
//
//	undo log   every accepted re-read, newest last. An element that fails
//	           undoes the re-reads made while it was tried, newest first;
//	           so does every lookahead, a separator whose element does not
//	           follow, and a left-recursion growth attempt that does not grow.
//	memo       each entry records the highest token index its computation
//	           looked at (maxExamined), lookahead included. Accepting a
//	           re-read of token p moves the entries that looked at p or later
//	           into the undo record (the stash); undoing it drops the entries
//	           computed from the new tokens and puts the stashed ones back,
//	           because the old tokens are back exactly. Entries still being
//	           computed (left-recursion guards and growing seeds) are never
//	           moved: the recursion relies on them.
//	work       one counter for everything done after the first re-read,
//	           capped by the budget below; past it the parse fails closed.
//
// # Look, then commit
//
// A re-read first PEEKS at the token in the new mode, changing nothing, and
// commits only when the peeked token is the expected one, so a reading that
// does not fit costs one token. (Committing and undoing it moved every live
// override after the token twice: O(n²), 28 s for 16 KB in the TypeScript
// port's fourth security review.)
//
// # Cost
//
// Each re-read must cost what it changes, not what exists. Memo entries are
// therefore also filed in BUCKETS by maxExamined, and accepting a re-read of
// token p visits only the buckets at or past p:
//
//	maxExamined:  0    1    2      3    4
//	bucket:       {a}  {}   {b,c}  {}   {d}      takeFrom(3) visits 4, 3
//
// (A scan of the whole memo per re-read made valid input with one correction
// per statement quadratic: 16 s for 16,000 statements in the TypeScript
// port's first draft.) A bucket may hold stale references, to entries since
// removed or filed again elsewhere; they are skipped, and visiting them is
// charged.
//
// Two limits bound the rest, and going over either fails the parse closed
// with a parse error, never a guess:
//
//	attempts   RelexCapFactor × (relexable tokens seen) + RelexCapBase
//	work       RelexWorkFactor × rules × (tokens seen)
//	             + RelexCharFactor × (bytes seen) + RelexWorkBase
//
// Once anything was re-read, every element match, memo hit, skipped newline,
// token lexed (plus its bytes), reading reused, override moved, memo bucket
// visited and memo entry moved is charged. Charging every step, not the
// steps one review found expensive, is what bounds paths nobody has found
// yet: the TypeScript port's security reviews each found one the budget
// before them missed. Work before the first re-read is not charged: it is the
// ordinary packrat parse every token-slice parser does too.
//
// # Lookahead
//
// A lookahead's re-reads are undone with it, so `&(X)` succeeds when the
// token COULD be re-read as X, even if the stream the parse keeps does not
// have X there; `!(X)` fails in the same case. Grammar authors should not
// use a positive lookahead as a guard that a security decision depends on.

import (
	"errors"
	"fmt"
	"math"

	grammartools "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
)

// Re-read attempts are capped at RelexCapFactor × (relexable tokens seen) +
// RelexCapBase (spec F12 §7).
const (
	RelexCapFactor = 4
	RelexCapBase   = 64
)

// The work budget is RelexWorkFactor × rules × (tokens seen) +
// RelexCharFactor × (bytes seen) + RelexWorkBase (spec F12 §7). Ordinary code
// costs a small multiple of rules × tokens (about 1.2 for ES2025 in the
// TypeScript port), so the factor leaves a wide margin; the character term
// keeps a file with one huge comment parseable now that re-lexing is charged
// by the byte.
const (
	RelexWorkFactor = 16
	RelexCharFactor = 8
	RelexWorkBase   = 1 << 20
)

// Refusals of a lazy parse. Each is the Err of the *GrammarParseError
// returned (match with errors.Is); the message starts with its text.
var (
	// ErrRelexLimit: more re-read attempts than the cap allows. The message
	// ends with the cap, "(N attempts)".
	ErrRelexLimit = errors.New("re-lex limit exceeded; the input is too ambiguous to parse")
	// ErrRelexBudget: re-reading cost more than the work budget allows. The
	// message ends with "(spent > budget)".
	ErrRelexBudget = errors.New("re-lex work budget exceeded; the input is too ambiguous to parse")
	// ErrLexerFailed: the lexer itself returned an error (an unknown mode, a
	// refused configuration, a broken contract). The lexer's message follows.
	ErrLexerFailed = errors.New("the lexer failed")
	// ErrLazyParserReused: Parse called twice on a parser built with
	// NewGrammarParserWithLexer, which reads its lexer once.
	ErrLazyParserReused = errors.New("this parser already ran; build a new one with NewGrammarParserWithLexer")
	// ErrLazyPreParseHooks: pre-parse hooks need the whole token list.
	ErrLazyPreParseHooks = errors.New("pre-parse hooks need the whole token list; a parser built with NewGrammarParserWithLexer reads tokens lazily")
	// ErrInputDoesNotLex: the stream ended at text that does not lex, not at
	// EOF.
	ErrInputDoesNotLex = errors.New("the input does not lex to its end")
)

// RelexStats is the F12 accounting of a lazy parse: re-read attempts, the
// work charged since the first one, and the budget at the input size seen.
// All zero for a parser over a token slice. Deterministic, so tests assert
// on it instead of on wall-clock time.
type RelexStats struct {
	Attempts int
	Work     int64
	Budget   int64
}

// compileRelex resolves the grammar's relex rules for the engine: per
// expected-id (the interned token name a kTok reports), the ways to re-read
// a token as it, and the union of every rule's `from` kinds. A rule that the
// grammar-tools parser could never have produced (an empty name or mode, EOF
// or LEX_ERROR, a target among its sources) is refused: a hand-built grammar
// must not get past what a .grammar file cannot.
func (c *Compiled) compileRelex(rules []grammartools.RelexRule) error {
	if len(rules) == 0 {
		return nil
	}
	if err := checkRelexSize(rules); err != nil {
		return err
	}
	c.relexTables = make([]*relexTable, len(c.expNames))
	seen := map[string]bool{}
	var kinds []relexKind
	order := 0
	for _, r := range rules {
		if err := checkRelexRule(r); err != nil {
			return err
		}
		for _, from := range r.From {
			if !seen[from] {
				seen[from] = true
				kinds = append(kinds, relexKind{from, stringToTokenType(from)})
			}
		}
		id, ok := c.expIDs[r.Target]
		if !ok {
			continue // the grammar never expects this token, so never re-reads it
		}
		if c.relexTables[id] == nil {
			c.relexTables[id] = newRelexTable()
		}
		for _, from := range r.From {
			c.relexTables[id].add(order, from, stringToTokenType(from), r.Mode)
			order++
		}
	}
	c.relexable = newKindSet(kinds)
	return nil
}

// checkRelexSize holds a hand-built grammar to the caps a `relex:` section
// is parsed under (grammartools.MaxRelexRules, MaxRelexFrom and
// MaxRelexPairs), so the tables stay as small as a .grammar file allows.
func checkRelexSize(rules []grammartools.RelexRule) error {
	if len(rules) > grammartools.MaxRelexRules {
		return fmt.Errorf("parser: too many relex rules: %d (max %d)", len(rules), grammartools.MaxRelexRules)
	}
	pairs := 0
	for _, r := range rules {
		if len(r.From) > grammartools.MaxRelexFrom {
			return fmt.Errorf("parser: relex rule (line %d) has %d sources (max %d)",
				r.LineNumber, len(r.From), grammartools.MaxRelexFrom)
		}
		pairs += len(r.From)
	}
	if pairs > grammartools.MaxRelexPairs {
		return fmt.Errorf("parser: too many relex (target, from) pairs: %d (max %d)", pairs, grammartools.MaxRelexPairs)
	}
	return nil
}

func checkRelexRule(r grammartools.RelexRule) error {
	bad := r.Target == "" || r.Mode == "" || len(r.From) == 0
	for _, name := range append([]string{r.Target}, r.From...) {
		if name == "" || name == "EOF" || name == lexer.LexErrorTypeName {
			bad = true
		}
	}
	for _, from := range r.From {
		if from == r.Target {
			bad = true
		}
	}
	if bad {
		return fmt.Errorf("parser: malformed relex rule (line %d): %s from %v in mode %q",
			r.LineNumber, r.Target, r.From, r.Mode)
	}
	return nil
}

// memoRef is a memo entry as the bucket index and the stash keep it: its
// slot, the position whose chain it belongs to, and its maxExamined.
type memoRef struct {
	pos, slot, examined int32
}

// relexEntry is one accepted re-read: how to undo it in the source, and the
// memo entries it made stale, to put back when it is undone.
type relexEntry struct {
	undo  relexUndo
	stash []memoRef
}

// Values of lazyState.state besides a maxExamined (>= 0).
const (
	slotInProgress = -1 // the rule is still being computed: in no bucket, never moved
	slotRemoved    = -2 // unlinked from its chain by an invalidation
)

// lazyState is everything a lazy parse adds to parseState.
//
// The memo itself is the token-slice engine's: slots in per-position chains
// (head and slots in parseState), so lookups, results, heights and the flat
// tree work exactly as for a token slice. Invalidation unlinks a slot from
// its chain (charged per link walked) and putting it back links it in again.
type lazyState struct {
	src  tokenSource
	opts Options

	// state[slot] is the slot's maxExamined while it is in the memo, or
	// slotInProgress / slotRemoved; slots past its end are in progress.
	state   []int32
	buckets [][]memoRef
	// seed[slot] is, for a left-recursive rule still growing, the furthest
	// token its current seed looked at (-1: no seed yet). A rule that hits
	// the seed depends on those tokens like a hit on a finished entry would
	// (see noteHit); slots past its end have no seed. seedLog[slot] is the
	// undo-log length when the seed was marked: the re-reads above it were
	// made by the growth attempt in progress (see staleSeed).
	seed    []int32
	seedLog []int32

	log      []relexEntry
	attempts int
	// work is the parser's own work since the first re-read; workBefore the
	// source's work before it, which the budget leaves out.
	work       int64
	workBefore int64
	// cur is the highest token index the computation in progress looked at.
	cur int
}

func newLazyState(src tokenSource, opts Options) *lazyState {
	return &lazyState{src: src, opts: opts}
}

// spent is the work charged since the first re-read.
func (lz *lazyState) spent() int64 {
	return satAdd(lz.work, lz.src.workCount()-lz.workBefore)
}

// budget is the work budget at the input size seen so far.
func (lz *lazyState) budget(rules int) int64 {
	if rules < 1 {
		rules = 1
	}
	b := satMul(satMul(RelexWorkFactor, int64(rules)), int64(lz.src.tokensSeen()))
	return satAdd(satAdd(b, satMul(RelexCharFactor, int64(lz.src.charsSeen()))), RelexWorkBase)
}

func (lz *lazyState) stats(rules int) RelexStats {
	st := RelexStats{Attempts: lz.attempts, Budget: lz.budget(rules)}
	if lz.attempts > 0 {
		st.Work = lz.spent()
	}
	return st
}

// satAdd and satMul are int64 arithmetic that saturates instead of wrapping,
// so a budget can never overflow into a small number. (Inputs are never
// negative.)
func satAdd(a, b int64) int64 {
	if a > math.MaxInt64-b {
		return math.MaxInt64
	}
	return a + b
}

func satMul(a, b int64) int64 {
	if a != 0 && b > math.MaxInt64/a {
		return math.MaxInt64
	}
	return a * b
}

// file records a finished memo entry's maxExamined and files it in its
// bucket.
func (lz *lazyState) file(ref memoRef) {
	lz.setState(ref.slot, ref.examined)
	for len(lz.buckets) <= int(ref.examined) {
		lz.buckets = append(lz.buckets, nil)
	}
	lz.buckets[ref.examined] = append(lz.buckets[ref.examined], ref)
}

// unlink removes slot from the chain at pos and returns the links walked.
func (s *parseState) unlink(pos, slot int32) int64 {
	walked := int64(1)
	if s.head[pos] == slot {
		s.head[pos] = s.slots[slot].next
		return walked
	}
	for i := s.head[pos]; i >= 0; i = s.slots[i].next {
		walked++
		if s.slots[i].next == slot {
			s.slots[i].next = s.slots[slot].next
			break
		}
	}
	return walked
}

// takeFrom removes from the memo, and returns, the entries with maxExamined
// >= index, and the work done (buckets, references and links visited). A
// bucket may hold stale references (to entries removed since, or filed again
// elsewhere): an entry is taken only from the bucket its state names.
func (s *parseState) takeFrom(index int) ([]memoRef, int64) {
	lz := s.lz
	var taken []memoRef
	var work int64
	for at := len(lz.buckets) - 1; at >= index; at-- {
		work++
		for _, ref := range lz.buckets[at] {
			work++
			if lz.state[ref.slot] == int32(at) {
				work += s.unlink(ref.pos, ref.slot)
				lz.state[ref.slot] = slotRemoved
				taken = append(taken, ref)
			}
		}
	}
	if index < len(lz.buckets) {
		clear(lz.buckets[index:])
		lz.buckets = lz.buckets[:index]
	}
	return taken, work
}

// putBack restores a stashed memo entry: the old tokens are back exactly, so
// its result is right again. Any other entry for the same rule at that
// position goes first (rollback has already removed every entry computed
// from the undone tokens, so there should be none; this keeps one entry per
// key whatever happens). Returns the links walked.
func (s *parseState) putBack(ref memoRef) int64 {
	rule := s.slots[ref.slot].rule
	var walked int64
	for i := s.head[ref.pos]; i >= 0; i = s.slots[i].next {
		walked++
		if s.slots[i].rule == rule {
			walked += s.unlink(ref.pos, i)
			s.lz.setState(i, slotRemoved)
			break
		}
	}
	s.slots[ref.slot].next = s.head[ref.pos]
	s.head[ref.pos] = ref.slot
	s.lz.file(ref)
	return walked
}

// parseRuleBodyLazy is parseRuleBody for a lazy parse: it also tracks how
// far the rule looks, apart from its caller, and files the rule's memo slot
// with that once it is finished, so a re-read of anything it looked at
// invalidates it. (A wrapper, so the token-slice path through
// parseRuleBody has no F12 branches at all.)
func (s *parseState) parseRuleBodyLazy(id int32, rule *compiledRule) int32 {
	lz := s.lz
	startPos := s.pos
	si := int32(len(s.slots)) // the slot parseRuleBody's memoInsert appends
	outer := lz.cur
	lz.cur = startPos
	node := s.parseRuleBody(id, rule)
	mine := lz.cur
	lz.cur = max(mine, outer)
	if int(si) < len(s.slots) { // (no slot: the memo table was full)
		lz.file(memoRef{int32(startPos), si, int32(mine)})
	}
	return node
}

// noteHit records that a memo hit on slot si looked as far as the entry
// did.
//
// A slot still in progress belongs to an ancestor rule. While that ancestor
// is a left-recursive rule growing its match, the slot holds its current
// seed, and a hit returns the seed's tree: the caller now depends on every
// token the seed looked at, exactly as for a finished entry. That is easy to
// miss, because the ancestor's own mark covers those tokens too, but the
// caller's entry is filed on its own and can outlive the ancestor's attempt:
//
//	a = & ( a ) b X | Y Z ;    b = a ;
//
// b, first computed inside a's growth, hits a's seed Y Z and ends after Z.
// Filed with a mark of its own start only, b would survive a later re-read
// of Z as Q, and be replayed with a tree whose Z is now a Q, which no rule
// derives. With the seed's mark (markSeed), the re-read takes b too. (Before
// the first seed there is nothing to depend on: the hit fails whatever the
// tokens are.)
func (lz *lazyState) noteHit(si int32) {
	m := int32(slotInProgress)
	if int(si) < len(lz.state) {
		m = lz.state[si]
	}
	if m == slotInProgress && int(si) < len(lz.seed) {
		m = lz.seed[si]
	}
	if int(m) > lz.cur {
		lz.cur = int(m)
	}
}

// markSeed records how far the seed of a growing left-recursive rule (slot
// si) looked, before each growth attempt re-runs the body.
func (lz *lazyState) markSeed(si int32, mark int) {
	for len(lz.seed) <= int(si) {
		lz.seed = append(lz.seed, -1)
		lz.seedLog = append(lz.seedLog, 0)
	}
	lz.seed[si] = int32(mark)
	lz.seedLog[si] = int32(len(lz.log))
}

// staleSeed reports whether a hit on slot si would return a seed built from
// tokens that have been re-read since: si is a left-recursive rule growing
// its match, and the growth attempt in progress re-read a token the seed
// looked at. Its tree would then mix two readings of the stream:
//
//	c = & ( c ) b Z | Y Z ;    b = & ( b ) c Q Q | Y Q ;
//
// On "yzzz", c's seed is Y Z. Growing c calls b, whose own seed Y Q re-reads
// that Z as Q, and growing b then hits c's seed: c(Y, Z) over a token that
// is now a Q, which c cannot derive. The seed cannot be recomputed in place
// (the growth loop holds its slot), so the hit fails instead, as a hit on a
// rule's own start does before its first seed. Failing can only lose a
// parse, never accept a wrong tree; and the failure itself depends on the
// re-read, which the caller's mark (raised by noteHit) records.
//
// Every element the growth attempt runs was entered after the seed was
// marked, so it can only undo re-reads above seedLog: the entries there are
// exactly the attempt's re-reads still in effect. Each one checked costs a
// unit of work.
func (s *parseState) staleSeed(si int32) bool {
	lz := s.lz
	if int(si) < len(lz.state) && lz.state[si] != slotInProgress {
		return false // a finished entry: invalidation keeps it current
	}
	if int(si) >= len(lz.seed) || lz.seed[si] < 0 {
		return false // no seed yet: the hit fails whatever the tokens are
	}
	mark := int(lz.seed[si])
	from := min(int(lz.seedLog[si]), len(lz.log))
	for _, e := range lz.log[from:] {
		s.charge(1)
		if e.undo.index <= mark {
			return true
		}
	}
	return false
}

// setState sets a slot's state, growing the table (new slots are in
// progress until filed).
func (lz *lazyState) setState(slot, v int32) {
	for len(lz.state) <= int(slot) {
		lz.state = append(lz.state, slotInProgress)
	}
	lz.state[slot] = v
}

// growLazy is one left-recursion growth attempt of a lazy parse: it reports
// whether body matched past prevEnd, and when it did not, undoes the
// re-reads the attempt made, so the result kept is the one built from the
// tokens as they were.
func (s *parseState) growLazy(body *node, prevEnd int) bool {
	mark := len(s.lz.log)
	if s.match(body) && s.pos > prevEnd {
		return true
	}
	s.undoRelexTo(mark)
	return false
}

// ---------------------------------------------------------------------------
// The parseState side
// ---------------------------------------------------------------------------

// need makes token index i readable (lexing up to it) and records that the
// computation in progress looked at it. Past the end of the stream, tok()
// answers s.eof, which need sets: a synthetic EOF after a real EOF, exactly
// as for a token slice, or the LEX_ERROR itself when one ended the stream.
func (s *parseState) need(i int) {
	lz := s.lz
	if i > lz.cur {
		lz.cur = i
	}
	if i < len(s.tokens) || s.exceeded {
		return
	}
	lz.src.fill(&s.tokens, i)
	// One memo chain head per position, up to one past the last token. It
	// never shrinks: entries past a truncation were all unlinked.
	for len(s.head) <= len(s.tokens) {
		s.head = append(s.head, -1)
	}
	s.checkLazy()
	s.lazyTokenLimit()
	if i >= len(s.tokens) {
		s.setPastEnd()
	}
}

// skipNewlinesLazy is skipNewlines for a lazy parse: each newline is lexed
// as it is reached, and stepping over it is charged.
func (s *parseState) skipNewlinesLazy() {
	for {
		s.need(s.pos)
		if s.pos >= len(s.tokens) || !isNewline(&s.tokens[s.pos]) {
			return
		}
		s.pos++
		s.charge(1)
	}
}

// relexMark is the undo-log length, for undoRelexTo (0 for a token slice).
func (s *parseState) relexMark() int {
	if s.lz == nil {
		return 0
	}
	return len(s.lz.log)
}

// undoRelexTo undoes the re-reads made since relexMark returned mark.
func (s *parseState) undoRelexTo(mark int) {
	if s.lz != nil && len(s.lz.log) > mark {
		s.rollback(mark)
	}
}

// setPastEnd sets the token read past the end of the stream.
func (s *parseState) setPastEnd() {
	n := len(s.tokens)
	if n == 0 {
		s.eof = lexer.Token{Type: lexer.TokenEOF, TypeName: "EOF"}
		return
	}
	last := s.tokens[n-1]
	if isLexError(&last) {
		s.eof = last
		return
	}
	s.eof = lexer.Token{Type: lexer.TokenEOF, TypeName: "EOF", Line: last.Line, Column: last.Column}
}

// charge counts units of work once anything was re-read, and checks the
// budget.
func (s *parseState) charge(units int64) {
	if s.lz.attempts > 0 {
		s.lz.work += units
		s.checkLazy()
	}
}

// checkLazy runs after any call into the source: a lexer failure is fatal,
// and once anything was re-read, so is going over the budget.
func (s *parseState) checkLazy() {
	lz := s.lz
	if err := lz.src.failure(); err != nil {
		s.failWith(ErrLexerFailed, err.Error())
	}
	if lz.attempts > 0 {
		if spent, budget := lz.spent(), lz.budget(len(s.c.rules)); spent > budget {
			s.failWith(ErrRelexBudget, fmt.Sprintf("%d > %d", spent, budget))
		}
	}
}

// failWith raises the sticky limit flag with a detail for the message (the
// first cause wins).
func (s *parseState) failWith(cause error, detail string) {
	if !s.exceeded {
		s.fail(cause)
		s.limitDetail = detail
	}
}

// matchLazy is match for a lazy parse: it charges the element, and if the
// element fails, undoes the re-reads made while it was tried, so whatever is
// tried next sees the original tokens.
func (s *parseState) matchLazy(n *node) bool {
	s.charge(1)
	if s.exceeded {
		return false
	}
	mark := len(s.lz.log)
	s.lzDirect = true
	ok := s.match(n)
	if !ok {
		s.undoRelexTo(mark)
	}
	return ok
}

// tryRelex tries to re-read the token at the cursor as n's token, per the
// relex rules. On success the re-read is logged for undo, the stale memo
// entries are moved into the log, and the new token is consumed.
func (s *parseState) tryRelex(n *node) bool {
	lz := s.lz
	pos := s.pos
	// Past the end this is the EOF or LEX_ERROR that ended the stream,
	// which no rule re-reads (checkRelexRule refuses both as a source).
	mode := s.c.relexTables[n.exp].modeFor(s.tok())
	if mode == "" {
		return false
	}

	limit := RelexCapFactor*lz.src.relexableCount() + RelexCapBase
	if lz.attempts >= limit {
		s.failWith(ErrRelexLimit, fmt.Sprintf("%d attempts", limit))
		return false
	}
	if lz.attempts == 0 {
		lz.workBefore = lz.src.workCount()
	}
	lz.attempts++

	// Look before committing: a reading that does not fit changes nothing
	// and costs one token.
	peeked, ok := lz.src.peekAt(&s.tokens, pos, mode)
	s.checkLazy()
	if s.exceeded || !ok || !tokenHasType(&peeked, n.name, n.tokType) {
		return false
	}
	undo, ok := lz.src.relexAt(&s.tokens, pos, mode)
	s.checkLazy()
	if !ok {
		return false
	}
	if s.exceeded || pos >= len(s.tokens) || !tokenHasType(&s.tokens[pos], n.name, n.tokType) {
		// A source whose peek and commit disagree; never keep its reading.
		lz.src.undo(&s.tokens, undo)
		return false
	}
	var stash []memoRef
	if relexConservativeMemo {
		s.wipeMemo()
	} else {
		var work int64
		stash, work = s.takeFrom(pos)
		lz.work += work + int64(len(stash))
	}
	lz.log = append(lz.log, relexEntry{undo, stash})
	s.resetFurthest(pos)
	// Moving the stale entries was charged: over the budget, the sticky
	// flag goes up here and every matcher fails from the next step on.
	s.checkLazy()
	s.stack = append(s.stack, int32(pos))
	s.advance()
	return true
}

// rollback undoes the re-reads newer than mark, newest first.
//
// For a re-read of token p: accepting it moved the entries that looked at p
// or later (computed from the old tokens) into its record; now the entries
// that looked at p or later were computed from the new tokens, so they go,
// and the recorded ones come back. Backtracking therefore never recomputes,
// or re-reads, what it had already worked out for the original tokens.
func (s *parseState) rollback(mark int) {
	lz := s.lz
	for len(lz.log) > mark {
		e := lz.log[len(lz.log)-1]
		lz.log[len(lz.log)-1] = relexEntry{}
		lz.log = lz.log[:len(lz.log)-1]
		lz.src.undo(&s.tokens, e.undo)
		if relexConservativeMemo {
			s.wipeMemo()
		} else {
			_, work := s.takeFrom(e.undo.index)
			lz.work += work + int64(len(e.stash))
			for _, ref := range e.stash {
				lz.work += s.putBack(ref)
			}
		}
		s.resetFurthest(e.undo.index)
		s.checkLazy()
	}
}

// relexConservativeMemo is a test knob: when set, every accepted re-read and
// every undo drops ALL finished memo entries and puts nothing back, through
// wipeMemo, which shares no code with takeFrom, putBack or the buckets. That
// is always sound (a memo is only a cache), so a test can compare the precise
// invalidation above with it: any difference in a parse's result is a memo
// entry that was kept or restored when it should not have been.
var relexConservativeMemo = false

// wipeMemo (test knob only) unlinks every finished memo entry from every
// chain, keeping the entries still being computed.
func (s *parseState) wipeMemo() {
	lz := s.lz
	for p := range s.head {
		prev := int32(-1)
		for i := s.head[p]; i >= 0; i = s.slots[i].next {
			if int(i) < len(lz.state) && lz.state[i] != slotInProgress {
				lz.state[i] = slotRemoved
				if prev < 0 {
					s.head[p] = s.slots[i].next
				} else {
					s.slots[prev].next = s.slots[i].next
				}
				continue
			}
			prev = i
		}
	}
	lz.buckets = lz.buckets[:0]
}

// resetFurthest forgets failure information at or past index: it described
// other tokens.
func (s *parseState) resetFurthest(index int) {
	if s.furthestPos >= index {
		s.furthestPos = 0
		s.furthestExpected = s.furthestExpected[:0]
	}
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

// NewGrammarParserWithLexer returns a parser that pulls tokens from lx as it
// goes (F12), so the grammar's relex rules (ParserGrammar.Relex, from a
// `relex:` section) can correct the lexer's first guess:
//
//	tg, _ := grammartools.ParseTokenGrammar(tokens) // has `group div:`
//	pg, _ := grammartools.ParseParserGrammar(
//	    "relex:\n  SLASH from REGEX in mode div\nexpr = NAME { SLASH NAME } ;")
//	c, _ := lexer.Compile(tg)
//	p := parser.NewGrammarParserWithLexer[lexer.LexerSnapshot](
//	    c.NewLexer("a / b / c"), pg, parser.Options{})
//	ast, err := p.Parse() // the guess REGEX "/ b /" is re-read as SLASH
//
// (The type argument is the lexer's snapshot type; Go does not infer it from
// a concrete lexer. ExampleNewGrammarParserWithLexer runs this.)
//
// lx must be at the start of its input (Offset 0) and used by nothing else:
// the parser claims it (ResumableLexer.Claim), and refuses a lexer that is
// not at offset 0 or that another parser has claimed (Parse then returns
// ErrLexerInUse). Moving the lexer during the parse fails it (ErrLexerFailed,
// wrapping ErrLexerMoved). With no
// relex rules the parse gives exactly what NewGrammarParser gives on the
// lexer's Tokenize output, tree and errors alike (the differential test
// checks it over the repository's grammars), except that the stack-frame
// budget charges a lazy rule level about twice (see HardMaxFrames), so
// input nested deeply enough to reach it is refused at about half the depth. Where the lexer finds text it
// cannot lex, the parse fails only if it needs that text, and never succeeds
// on the end the lexer reports after it.
//
// The parser is single-use (a second Parse is ErrLazyParserReused) and
// refuses pre-parse hooks (ErrLazyPreParseHooks), which need the whole token
// list. Options.MaxTokens bounds the tokens lexed. RelexStats reports the
// attempts and work of the parse. Errors of a lazy parse beyond the usual
// syntax errors are listed with ErrRelexLimit and its neighbours.
func NewGrammarParserWithLexer[S any](lx ResumableLexer[S], grammar *grammartools.ParserGrammar, opts Options) *GrammarParser {
	c, err := compileCached(grammar)
	p := &GrammarParser{compiled: c, compileErr: err, opts: opts}
	if err != nil {
		return p
	}
	if err := claimFreshLexer(lx); err != nil {
		p.compileErr = &GrammarParseError{Message: err.Error(), Err: ErrLexerInUse}
		return p
	}
	p.lazy = newLexerTokenSource(lx, c.relexable)
	return p
}

// RelexStats reports the F12 accounting of the last Parse of a parser built
// with NewGrammarParserWithLexer: attempts, work since the first attempt,
// and the budget at the input size seen. Zero for a token-slice parser.
func (p *GrammarParser) RelexStats() RelexStats { return p.stats }

// parseLazy is Compiled.Parse for a lazy token source.
func (c *Compiled) parseLazy(src tokenSource, opts Options) (ast *ASTNode, stats RelexStats, err error) {
	defer func() {
		if r := recover(); r != nil {
			ast, err = nil, fmt.Errorf("parser: internal error: %v", r)
		}
	}()
	if len(opts.PreParse) > 0 {
		return nil, stats, &GrammarParseError{Message: ErrLazyPreParseHooks.Error(), Err: ErrLazyPreParseHooks}
	}
	_, start, err := c.prepare(nil, opts)
	if err != nil {
		return nil, stats, err
	}
	s := c.pool.Get().(*parseState)
	s.reset(nil, opts)
	s.lz, s.slow = newLazyState(src, opts), true
	ast, err = s.run(start)
	stats = s.lz.stats(len(c.rules))
	s.release()
	if err != nil {
		return nil, stats, err
	}
	for _, hook := range opts.PostParse {
		ast = hook(ast)
	}
	return ast, stats, nil
}

// lazyEnd is the end-of-parse check of a lazy parse, after the usual ones:
// the sticky refusals once more (the end checks read on and charge), and the
// stream must have ended at a real EOF. The source already stops at a
// LEX_ERROR, and nothing consumes one; this is the second, independent check.
func (s *parseState) lazyEnd() error {
	if err := s.limitError(); err != nil {
		return err
	}
	n := len(s.tokens)
	if n == 0 || !isEOF(&s.tokens[n-1]) {
		tok := s.eof
		if n > 0 {
			tok = s.tokens[n-1]
		}
		return &GrammarParseError{Message: ErrInputDoesNotLex.Error(), Tok: tok, Err: ErrInputDoesNotLex}
	}
	return nil
}

// lazyTokenLimit enforces Options.MaxTokens, and the int32 index space, on
// the tokens a lazy parse has lexed.
func (s *parseState) lazyTokenLimit() {
	n := len(s.tokens)
	switch {
	case s.lz.opts.MaxTokens > 0 && n > s.lz.opts.MaxTokens:
		s.failWith(ErrMaxTokens, fmt.Sprint(s.lz.opts.MaxTokens))
	case n >= flatIndexLimit:
		s.failWith(ErrMaxTokens, fmt.Sprint(flatIndexLimit))
	}
}

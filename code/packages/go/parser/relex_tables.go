package parser

// relex_tables.go — constant-work lookups for the relex rules (F12, #22360)
// =========================================================================
//
// The parser asks two questions about the relex rules, at every token:
//
//  1. Is this token of a kind some rule may re-read? (the token source asks,
//     to decide whether to keep the lexer state before it)
//  2. The grammar expected token X here and found token t: which rule, if
//     any, re-reads t as X, and in which lexer mode? (tryRelex asks)
//
// The first port answered both by scanning a list of kinds. That costs work
// proportional to the size of the `relex:` section on every token, and none
// of it was charged to the work budget: a grammar with thousands of rules
// made every token slow without ever tripping the budget. The security
// review of the Python port measured about 60 ms per token at 1024 rules of
// 64 sources each.
//
// Both answers are now hash lookups: at most two per question, however many
// rules there are.
//
// # The matching rule, as two lookups
//
// A token t "is of kind k" by matchToken's rule (tokenHasType):
//
//	t is not a LEX_ERROR, and
//	  t's type name == k                                   (lookup 1)
//	  or t's built-in type == k's built-in type, when k's
//	     built-in type is not the catch-all TokenName       (lookup 2)
//
// So a set of kinds is two hash sets, one of names and one of built-in
// types (never TokenName), and "is t in the set" is two lookups.
//
// # First match wins, as two lookups
//
// tryRelex used the FIRST rule, in declaration order, whose source matched.
// A token can match two different sources, one by name and one by built-in
// type, so the tables remember each source's declaration order and the
// lookup takes the earlier of its (at most) two hits:
//
//	rules (in order)          byName           byType
//	0: X from REGEX  mode a   REGEX -> (0, a)
//	1: X from SLASH  mode b   SLASH -> (1, b)  TokenSlash -> (1, b)
//
//	token {TypeName "SLASH", Type TokenSlash}: hits (1, b) twice -> mode b
//
// Only the first declaration of a source is kept: a later one could never
// have been reached by the scan either.

import "github.com/adhithyan15/coding-adventures/code/packages/go/lexer"

// kindSet is a set of token kinds with tokenHasType's matching rule. The
// zero value is the empty set.
type kindSet struct {
	names map[string]struct{}
	types map[lexer.TokenType]struct{} // never lexer.TokenName
}

// newKindSet builds the set of kinds.
func newKindSet(kinds []relexKind) kindSet {
	if len(kinds) == 0 {
		return kindSet{}
	}
	s := kindSet{names: make(map[string]struct{}, len(kinds)), types: map[lexer.TokenType]struct{}{}}
	for _, k := range kinds {
		s.names[k.name] = struct{}{}
		if k.typ != lexer.TokenName {
			s.types[k.typ] = struct{}{}
		}
	}
	return s
}

// empty reports whether the set has no kinds (no relex rules).
func (s kindSet) empty() bool { return len(s.names) == 0 }

// has reports whether t is of a kind in the set: exactly what calling
// tokenHasType for every kind and OR-ing the answers gives, in two lookups.
func (s kindSet) has(t *lexer.Token) bool {
	if len(s.names) == 0 || isLexError(t) {
		return false
	}
	if _, ok := s.names[tokenNameOf(t)]; ok {
		return true
	}
	if t.Type == lexer.TokenName {
		return false // TokenName never matches by built-in type
	}
	_, ok := s.types[t.Type]
	return ok
}

// tokenNameOf is the name tokenHasType compares: the type name, or the
// built-in type's name when there is none.
func tokenNameOf(t *lexer.Token) string {
	if t.TypeName != "" {
		return t.TypeName
	}
	return tokenTypeName(*t)
}

// relexChoice is one source's way to re-read a token: the lexer mode, and
// the declaration order of the source, which breaks ties.
type relexChoice struct {
	order int
	mode  string
}

// relexTable is, for one expected token, the ways to re-read a token found
// in its place, keyed both ways a token can match a source.
type relexTable struct {
	byName map[string]relexChoice
	byType map[lexer.TokenType]relexChoice // never lexer.TokenName
}

func newRelexTable() *relexTable {
	return &relexTable{byName: map[string]relexChoice{}, byType: map[lexer.TokenType]relexChoice{}}
}

// add records source from (with built-in type typ), re-read in mode, as the
// order-th source declared. A source already present keeps its first entry.
func (r *relexTable) add(order int, from string, typ lexer.TokenType, mode string) {
	if _, ok := r.byName[from]; !ok {
		r.byName[from] = relexChoice{order, mode}
	}
	if typ == lexer.TokenName {
		return
	}
	if _, ok := r.byType[typ]; !ok {
		r.byType[typ] = relexChoice{order, mode}
	}
}

// modeFor is the mode of the first declared source that t matches, or ""
// when none does: what the linear scan in declaration order found, in two
// lookups.
func (r *relexTable) modeFor(t *lexer.Token) string {
	if isLexError(t) {
		return ""
	}
	best, found := r.byName[tokenNameOf(t)]
	if t.Type != lexer.TokenName {
		if c, ok := r.byType[t.Type]; ok && (!found || c.order < best.order) {
			best, found = c, true
		}
	}
	if !found {
		return ""
	}
	return best.mode
}

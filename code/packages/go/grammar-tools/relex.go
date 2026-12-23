package grammartools

// relex.go — the F12 `relex:` section of a .grammar file
// ======================================================
//
// Some tokens cannot be read without knowing where the parser is. In
// ECMAScript `/` starts a regular expression where an expression may begin
// and is division everywhere else, and the lexer, which runs ahead of the
// parser, has to guess. A relex rule tells the parser how to correct a wrong
// guess (code/specs/F12-parser-driven-lexical-goals.md):
//
//	relex:
//	  SLASH  from REGEX                 in mode div
//	  REGEX  from SLASH | SLASH_EQUALS  in mode default
//
// The first line reads "when the grammar expects SLASH and finds a REGEX, lex
// that token again in lexer mode `div`; if that gives a SLASH, take it".
// Modes are the lexer's pattern groups (F04 / F10). The rules name no
// language: they are grammar data, and the shared parser (the parser
// package's lazy GrammarParser) applies them mechanically.
//
// # Section syntax
//
// The section starts at a line that is exactly `relex:` (not indented;
// trailing blanks are ignored) and runs over the indented, blank and comment
// lines after it; the first line at column 0 ends it, so the section may sit
// anywhere among the rules. Its lines are blanked before the EBNF parser
// runs, so every other line keeps its number and error messages still point
// at the right line.
//
//	line   text                                   after extraction
//	 1     relex:                                 (blank)
//	 2       SLASH from REGEX in mode div  # x    (blank)  -> rule, line 2
//	 3                                            (blank)
//	 4     expr = NAME { SLASH NAME } ;           expr = NAME { SLASH NAME } ;
//
// # What is refused, and why
//
//	malformed line          the shape is `TARGET from A | B in mode MODE`
//	a second section        two sections would have to be merged by guesswork
//	TARGET among its FROMs  a token cannot be re-read as itself
//	EOF or LEX_ERROR        EOF ends the stream; LEX_ERROR (text that lexed as
//	                        nothing) must never be accepted
//	(TARGET, FROM) twice    the mode to use would depend on rule order
//	the caps below          a hostile .grammar file stays cheap to read
//
// The line is split by hand on blanks and `|`, never by a backtracking
// regular expression, and its length is checked before it is split.
//
// The messages are the TypeScript and Rust ports' (the reference): only the
// length cap says "bytes", as Rust's does, because Go measures strings in
// bytes.

import (
	"fmt"
	"strings"
)

// RelexRule is one line of a `relex:` section: when the grammar expects
// Target and the token found is one of From, re-lex that token in lexer mode
// Mode.
type RelexRule struct {
	Target     string
	From       []string
	Mode       string
	LineNumber int
}

// Caps on a `relex:` section, the same in every port.
const (
	// MaxRelexRules is the most relex rules one grammar may declare (the F10
	// transition cap).
	MaxRelexRules = 4096
	// MaxRelexFrom is the most `from` terminals one relex rule may list.
	MaxRelexFrom = 64
	// MaxRelexLine is the longest relex line accepted, in bytes, checked
	// before the line is split.
	MaxRelexLine = 4096
	// MaxRelexPairs is the most (target, from) pairs one section may declare
	// in all. Without it MaxRelexRules × MaxRelexFrom allows 262,144 pairs,
	// and the parser's tables grow with them (#22360).
	MaxRelexPairs = 4096
)

// Messages of the `relex:` section. Each error reads "Line N: " followed by
// one of these (filled in where it has verbs).
const (
	// RelexMalformedMessage starts every malformed-line message; the reason
	// follows in parentheses, then RelexExpectedShape.
	RelexMalformedMessage = "Malformed relex rule"
	// RelexExpectedShape ends every malformed-line message.
	RelexExpectedShape = "expected 'TARGET from A | B in mode MODE'"
	// RelexDuplicateSectionMessage: a second `relex:` line.
	RelexDuplicateSectionMessage = "Duplicate 'relex:' section"
	// RelexLineTooLongMessage: a rule line over MaxRelexLine bytes.
	RelexLineTooLongMessage = "Relex rule longer than %d bytes"
	// RelexTooManyRulesMessage: more than MaxRelexRules rules.
	RelexTooManyRulesMessage = "Too many relex rules (max %d)"
	// RelexTooManyPairsMessage: more than MaxRelexPairs (target, from) pairs.
	RelexTooManyPairsMessage = "Too many relex (target, from) pairs (max %d)"
	// RelexDuplicatePairMessage: a (target, source) pair declared twice.
	RelexDuplicatePairMessage = "Relex rule for %s from %s already declared on line %d"
	// RelexUndefinedTokenMessage is ValidateParserGrammar's report of a relex
	// terminal missing from the token names it was given.
	RelexUndefinedTokenMessage = "Relex rule names undefined token '%s'"
	// RelexCrossTokenMessage is CrossValidate's report of a relex terminal
	// the .tokens file does not define.
	RelexCrossTokenMessage = "Error: Relex rule (line %d) names token '%s' which is not defined in the tokens file"
	// RelexCrossModeMessage is CrossValidate's report of a mode that is
	// neither `default` nor a group of the .tokens file.
	RelexCrossModeMessage = "Error: Relex rule (line %d) names lexer mode '%s' which is not a group in the tokens file"
)

// relexReserved are the token types a relex rule may not name.
var relexReserved = map[string]bool{"EOF": true, "LEX_ERROR": true}

// isRelexTerminal reports whether word is a terminal name: [A-Z_][A-Z0-9_]*.
func isRelexTerminal(word string) bool {
	if word == "" {
		return false
	}
	for i := 0; i < len(word); i++ {
		c := word[i]
		switch {
		case c >= 'A' && c <= 'Z', c == '_':
		case c >= '0' && c <= '9' && i > 0:
		default:
			return false
		}
	}
	return true
}

// isRelexMode reports whether word is a mode name: [A-Za-z_][A-Za-z0-9_]*.
func isRelexMode(word string) bool {
	if word == "" {
		return false
	}
	for i := 0; i < len(word); i++ {
		c := word[i]
		switch {
		case c >= 'A' && c <= 'Z', c >= 'a' && c <= 'z', c == '_':
		case c >= '0' && c <= '9' && i > 0:
		default:
			return false
		}
	}
	return true
}

// relexError is a positioned grammar error, in the package's usual form.
func relexError(lineNumber int, format string, args ...any) error {
	return fmt.Errorf("Line %d: %s", lineNumber, fmt.Sprintf(format, args...))
}

// extractRelexSection cuts the `relex:` section out of a .grammar source.
//
// It returns the source with the section's lines blanked and the rules. When
// the file has no section the source comes back unchanged and the rules are
// nil; an empty section gives an empty, non-nil slice. Every refusal is in
// the table at the top of this file.
func extractRelexSection(source string) (string, []RelexRule, error) {
	lines := strings.Split(source, "\n")
	// Fast path: no line is exactly `relex:`, so nothing changes.
	found := false
	for _, line := range lines {
		if strings.TrimRight(line, " \t\r") == "relex:" {
			found = true
			break
		}
	}
	if !found {
		return source, nil, nil
	}

	rules := []RelexRule{}
	seenSection, inSection := false, false
	seenPairs := map[[2]string]int{}

	for i, raw := range lines {
		lineNumber := i + 1
		line := strings.TrimRight(raw, " \t\r")
		if line == "relex:" {
			if seenSection {
				return "", nil, relexError(lineNumber, RelexDuplicateSectionMessage)
			}
			seenSection, inSection = true, true
			lines[i] = ""
			continue
		}
		if !inSection {
			continue
		}
		stripped := strings.TrimSpace(line)
		if stripped == "" || strings.HasPrefix(stripped, "#") {
			lines[i] = ""
			continue
		}
		if line[0] != ' ' && line[0] != '\t' {
			inSection = false // a rule at column 0 ends the section
			continue
		}
		if len(stripped) > MaxRelexLine {
			return "", nil, relexError(lineNumber, RelexLineTooLongMessage, MaxRelexLine)
		}
		body := stripped
		if hash := strings.IndexByte(body, '#'); hash >= 0 {
			body = body[:hash]
		}
		rule, err := parseRelexLine(strings.TrimSpace(body), lineNumber)
		if err != nil {
			return "", nil, err
		}
		if len(rules) >= MaxRelexRules {
			return "", nil, relexError(lineNumber, RelexTooManyRulesMessage, MaxRelexRules)
		}
		// Checked before the pairs are recorded, so seenPairs never holds
		// more than MaxRelexPairs entries.
		if len(seenPairs)+len(rule.From) > MaxRelexPairs {
			return "", nil, relexError(lineNumber, RelexTooManyPairsMessage, MaxRelexPairs)
		}
		for _, from := range rule.From {
			key := [2]string{rule.Target, from}
			if first, dup := seenPairs[key]; dup {
				return "", nil, relexError(lineNumber, RelexDuplicatePairMessage, rule.Target, from, first)
			}
			seenPairs[key] = lineNumber
		}
		rules = append(rules, rule)
		lines[i] = ""
	}
	return strings.Join(lines, "\n"), rules, nil
}

// parseRelexLine parses `TARGET from A | B in mode MODE` (the comment
// already removed). The checks run in the reference ports' order, so the
// same bad line gives the same reason in every language.
func parseRelexLine(body string, lineNumber int) (RelexRule, error) {
	bad := func(format string, args ...any) error {
		return relexError(lineNumber, "%s (%s); %s",
			RelexMalformedMessage, fmt.Sprintf(format, args...), RelexExpectedShape)
	}
	// Split on blanks and `|` without any backtracking regular expression.
	words := strings.Fields(strings.ReplaceAll(body, "|", " | "))
	if len(words) < 2 || words[1] != "from" {
		return RelexRule{}, bad("no 'from' after the target")
	}
	inAt := -1
	for k := len(words) - 1; k >= 0; k-- {
		if words[k] == "in" {
			inAt = k
			break
		}
	}
	if inAt < 3 || inAt+1 >= len(words) || words[inAt+1] != "mode" || len(words) != inAt+3 {
		return RelexRule{}, bad("no 'in mode MODE' at the end")
	}
	target := words[0]
	if !isRelexTerminal(target) {
		return RelexRule{}, bad("'%s' is not a terminal name", target)
	}
	mode := words[inAt+2]
	if !isRelexMode(mode) {
		return RelexRule{}, bad("'%s' is not a mode name", mode)
	}

	sources := words[2:inAt]
	from := make([]string, 0, (len(sources)+1)/2)
	listed := make(map[string]bool, len(from)) // a set: a hostile line stays linear
	for k, word := range sources {
		if k%2 == 1 {
			if word != "|" {
				return RelexRule{}, bad("sources must be separated by '|'")
			}
			continue
		}
		if !isRelexTerminal(word) {
			return RelexRule{}, bad("'%s' is not a terminal name", word)
		}
		if listed[word] {
			return RelexRule{}, bad("'%s' is listed twice", word)
		}
		listed[word] = true
		from = append(from, word)
	}
	if len(sources)%2 == 0 {
		return RelexRule{}, bad("a source list cannot end with '|'")
	}
	if len(from) > MaxRelexFrom {
		return RelexRule{}, bad("more than %d sources", MaxRelexFrom)
	}
	if listed[target] {
		return RelexRule{}, bad("'%s' cannot be re-read as itself", target)
	}
	for _, name := range append([]string{target}, from...) {
		if relexReserved[name] {
			return RelexRule{}, bad("'%s' cannot take part in a relex rule", name)
		}
	}
	return RelexRule{Target: target, From: from, Mode: mode, LineNumber: lineNumber}, nil
}

// validateRelexRules reports every relex terminal missing from tokenNames
// (ValidateParserGrammar's check; modes need the .tokens file, see
// crossValidateRelex).
func validateRelexRules(rules []RelexRule, tokenNames map[string]bool) []string {
	var issues []string
	for _, rule := range rules {
		for _, name := range append([]string{rule.Target}, rule.From...) {
			if !tokenNames[name] {
				issues = append(issues, fmt.Sprintf("Line %d: "+RelexUndefinedTokenMessage, rule.LineNumber, name))
			}
		}
	}
	return issues
}

// crossValidateRelex checks relex rules against the .tokens file: each
// terminal must be one the lexer can produce (definedTokens, which already
// holds the synthetic NEWLINE and EOF), and each mode `default` or one of its
// pattern groups. A rule naming a missing mode would otherwise only fail when
// a file first needs it.
func crossValidateRelex(tokenGrammar *TokenGrammar, rules []RelexRule, definedTokens map[string]bool) []string {
	var issues []string
	for _, rule := range rules {
		for _, name := range append([]string{rule.Target}, rule.From...) {
			if !definedTokens[name] {
				issues = append(issues, fmt.Sprintf(RelexCrossTokenMessage, rule.LineNumber, name))
			}
		}
		if _, ok := tokenGrammar.Groups[rule.Mode]; rule.Mode != "default" && !ok {
			issues = append(issues, fmt.Sprintf(RelexCrossModeMessage, rule.LineNumber, rule.Mode))
		}
	}
	return issues
}

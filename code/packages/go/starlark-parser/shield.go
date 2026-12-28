// shield.go -- keeping string literals out of the grammar's keyword literals.
//
// A grammar literal such as "not" or "return" matches a token by its text
// alone. A string token's text is its content, so without help
//
//	x = "not" + y      parses as   x = not (+y)
//	"return"           parses as   return
//
// and the program means something else, with no error (issue #24128).
//
// The grammar file is shared by every language's Starlark port, so it is left
// alone. Instead each STRING token gets a mark no grammar literal starts with
// before parsing, and loses it afterwards. Callers see the original values.
package starlarkparser

import (
	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
)

// mark is prefixed to every string while the grammar matches it.
const mark = "\x00"

// shieldStringsOnce returns the pre-parse hook of one parser. The parser keeps
// the hook's result as its token list and runs the hook again if Parse is
// called again, so the mark must be added only the first time.
func shieldStringsOnce() parser.PreParseHook {
	done := false
	return func(tokens []lexer.Token) []lexer.Token {
		if done {
			return tokens
		}
		done = true
		out := append([]lexer.Token(nil), tokens...)
		for i := range out {
			if out[i].TypeName == "STRING" {
				out[i].Value = mark + out[i].Value
			}
		}
		return out
	}
}

// unshieldStrings removes exactly the one mark the hook added, walking
// with an explicit stack so that a deep tree cannot exhaust the Go stack.
func unshieldStrings(root *parser.ASTNode) *parser.ASTNode {
	// The parser memoises subtrees, so remember which nodes are done.
	seen := map[*parser.ASTNode]bool{}
	stack := []*parser.ASTNode{root}
	for len(stack) > 0 {
		n := stack[len(stack)-1]
		stack = stack[:len(stack)-1]
		if n == nil || seen[n] {
			continue
		}
		seen[n] = true
		for i, child := range n.Children {
			switch c := child.(type) {
			case *parser.ASTNode:
				stack = append(stack, c)
			case lexer.Token:
				if c.TypeName == "STRING" {
					c.Value = c.Value[len(mark):]
					n.Children[i] = c
				}
			}
		}
	}
	return root
}

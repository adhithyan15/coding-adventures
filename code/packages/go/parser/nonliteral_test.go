package parser

import (
	"testing"

	grammartools "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
)

// file = "not" NAME | QUOTED ;  A QUOTED token whose text is "not" matches the
// literal only when its type is not listed.
func TestNonLiteralTokens(t *testing.T) {
	grammar := &grammartools.ParserGrammar{Rules: []grammartools.GrammarRule{{
		Name: "file",
		Body: grammartools.Alternation{Choices: []grammartools.GrammarElement{
			grammartools.Sequence{Elements: []grammartools.GrammarElement{
				grammartools.Literal{Value: "not"}, grammartools.RuleReference{Name: "NAME", IsToken: true},
			}},
			grammartools.Sequence{Elements: []grammartools.GrammarElement{
				grammartools.RuleReference{Name: "QUOTED", IsToken: true}, grammartools.RuleReference{Name: "NAME", IsToken: true},
			}},
		}},
	}}}
	tokens := []lexer.Token{
		{TypeName: "QUOTED", Value: "not"}, {TypeName: "NAME", Value: "x"}, {Type: lexer.TokenEOF, TypeName: "EOF"},
	}
	for _, listed := range [][]string{nil, {"QUOTED"}, {"OTHER"}} {
		tree, err := NewGrammarParserWithOptions(tokens, grammar, Options{NonLiteralTokens: listed}).Parse()
		if err != nil {
			t.Fatalf("%v: %v", listed, err)
		}
		if len(tree.Children) != 2 || tree.Children[0].(lexer.Token).Value != "not" {
			t.Errorf("%v: %v", listed, tree.Children)
		}
	}
	// The literal alone: listed means no match at all.
	only := &grammartools.ParserGrammar{Rules: []grammartools.GrammarRule{{Name: "file", Body: grammartools.Literal{Value: "not"}}}}
	word := []lexer.Token{{TypeName: "QUOTED", Value: "not"}, {Type: lexer.TokenEOF, TypeName: "EOF"}}
	if _, err := NewGrammarParserWithOptions(word, only, Options{}).Parse(); err != nil {
		t.Errorf("default: %v", err)
	}
	if _, err := NewGrammarParserWithOptions(word, only, Options{NonLiteralTokens: []string{"QUOTED"}}).Parse(); err == nil {
		t.Error("listed type matched the literal")
	}
}

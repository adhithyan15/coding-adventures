package starlarklexer

import (
	"fmt"
	"strings"
	"testing"
)

func values(source string) (out []string, problem string) {
	defer func() {
		if r := recover(); r != nil {
			problem = fmt.Sprint(r)
		}
	}()
	tokens, _ := TokenizeStarlark(source)
	for _, t := range tokens {
		if t.TypeName == "STRING" || t.TypeName == "BYTES" {
			out = append(out, t.TypeName+":"+t.Value)
		}
	}
	return out, ""
}

func TestStringLiterals(t *testing.T) {
	for source, want := range map[string]string{
		`"a\tb\x41\101\u00e9\U0001F600\a\b\f\v\r\0\'\\"` + "\n": "STRING:a\tbAAé😀\a\b\f\v\r\x00'\\",
		`r"\d" R'\n' rb"x"` + "\n":                              `STRING:\d|STRING:\n|BYTES:rb"x"`,
		`'"quoted"'` + "\n":                                     `STRING:"quoted"`,
		`'r"x"'` + "\n":                                         `STRING:r"x"`,
		"'''a\nb''' \"\"\"\"\"\"\r\n":                           "STRING:a\nb|STRING:",
		`"" "\""` + "\n":                                        `STRING:|STRING:"`,
		"x = (\"é\",\n \"z\")\n":                                "STRING:é|STRING:z",
	} {
		got, problem := values(source)
		if problem != "" || strings.Join(got, "|") != want {
			t.Errorf("%q = %q %s, want %q", source, strings.Join(got, "|"), problem, want)
		}
	}
}

func TestBadStringLiterals(t *testing.T) {
	for source, want := range map[string]string{
		`"\q"`:                  "escape",
		`"\x4"`:                 "escape",
		`"\400"`:                "escape",
		`"\ud800"`:              "escape",
		`"""a "b" c"""`:         "triple-quoted",
		`""" "+" """`:           "triple-quoted",
		"\"a\nb\"":              "newline",
		"x = \"abc":             "Unexpected character",
		"x = b\"\\\n\"":         "",
		`"""` + "\n" + `"x""""`: "triple-quoted",
	} {
		if _, problem := values(source + "\n"); want != "" && !strings.Contains(problem, want) {
			t.Errorf("%q: %q, want %q", source, problem, want)
		}
	}
}

// Inputs the token grammar never hands over, refused all the same.
func TestDecodeLiteralGuards(t *testing.T) {
	for _, source := range []string{"r", "x", `"abc`, `"a\`} {
		if _, _, problem := decodeLiteral(source); problem == "" {
			t.Errorf("%q accepted", source)
		}
	}
	if _, bad := unescape(`a\`); bad == "" {
		t.Error("trailing backslash accepted")
	}
	if _, bad := unescape(`\x`); bad == "" {
		t.Error("short escape accepted")
	}
}

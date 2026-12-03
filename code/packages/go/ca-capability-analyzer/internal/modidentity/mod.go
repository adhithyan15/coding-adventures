// Package modidentity extracts the module path and Go language version from a
// bounded go.mod snapshot without invoking the Go command or reading paths.
package modidentity

import (
	"fmt"
	goversion "go/version"
	"strconv"
	"strings"
	"unicode/utf8"
)

type token struct {
	value  string
	quoted bool
}

// Parse returns the unique module path and go directive version from data.
// The parser accepts quoted directive arguments and trailing // comments,
// rejects malformed or duplicate module/go directives, and does not infer a
// directive from inside a parenthesized block.
func Parse(data []byte) (string, string, error) {
	if !utf8.Valid(data) {
		return "", "", fmt.Errorf("go.mod is not valid UTF-8")
	}
	module, languageVersion := "", ""
	block := false
	for lineNumber, raw := range strings.Split(string(data), "\n") {
		line := strings.TrimSuffix(raw, "\r")
		tokens, err := tokenizeLine(line)
		if err != nil {
			return "", "", fmt.Errorf("go.mod line %d: %w", lineNumber+1, err)
		}
		if len(tokens) == 0 {
			continue
		}
		if block {
			if len(tokens) == 1 && !tokens[0].quoted && tokens[0].value == ")" {
				block = false
				continue
			}
			if !tokens[0].quoted && (tokens[0].value == "module" || tokens[0].value == "go") {
				return "", "", fmt.Errorf("go.mod line %d: %s directive is inside a block", lineNumber+1, tokens[0].value)
			}
			continue
		}
		if len(tokens) == 1 && !tokens[0].quoted && tokens[0].value == ")" {
			return "", "", fmt.Errorf("go.mod line %d: unmatched block terminator", lineNumber+1)
		}
		if !tokens[0].quoted && tokens[0].value == "module" {
			if module != "" {
				return "", "", fmt.Errorf("go.mod has duplicate module directives")
			}
			if len(tokens) != 2 || !validModulePath(tokens[1].value) {
				return "", "", fmt.Errorf("go.mod line %d: malformed module directive", lineNumber+1)
			}
			module = tokens[1].value
			continue
		}
		if !tokens[0].quoted && tokens[0].value == "go" {
			if languageVersion != "" {
				return "", "", fmt.Errorf("go.mod has duplicate go directives")
			}
			if len(tokens) != 2 || tokens[1].quoted || !validGoVersion(tokens[1].value) {
				return "", "", fmt.Errorf("go.mod line %d: malformed go directive", lineNumber+1)
			}
			languageVersion = "go" + tokens[1].value
			continue
		}
		if len(tokens) == 2 && tokens[1].value == "(" && !tokens[0].quoted && !tokens[1].quoted {
			if tokens[0].value != "require" && tokens[0].value != "exclude" && tokens[0].value != "replace" && tokens[0].value != "retract" && tokens[0].value != "tool" && tokens[0].value != "ignore" && tokens[0].value != "godebug" {
				return "", "", fmt.Errorf("go.mod line %d: invalid block directive", lineNumber+1)
			}
			block = true
		}
	}
	if block {
		return "", "", fmt.Errorf("go.mod has an unterminated block")
	}
	if module == "" || languageVersion == "" {
		return "", "", fmt.Errorf("go.mod must have exactly one module and go directive")
	}
	return module, languageVersion, nil
}

// ValidateToolchainVersion refuses a syntactically valid language version
// that requires a newer compiler than the pinned toolchain can provide.
func ValidateToolchainVersion(languageVersion, toolchainVersion string) error {
	if !goversion.IsValid(languageVersion) || !goversion.IsValid(toolchainVersion) {
		return fmt.Errorf("go.mod language or toolchain version is invalid")
	}
	if goversion.Compare(languageVersion, toolchainVersion) > 0 {
		return fmt.Errorf("go.mod language version %s is newer than toolchain %s", languageVersion, toolchainVersion)
	}
	return nil
}

func tokenizeLine(line string) ([]token, error) {
	var tokens []token
	for index := 0; index < len(line); {
		if isGoModWhitespace(line[index]) {
			_, size := utf8.DecodeRuneInString(line[index:])
			index += size
			continue
		}
		if strings.HasPrefix(line[index:], "//") {
			break
		}
		if line[index] == '"' {
			start := index
			quote := line[index]
			index++
			closed := false
			for index < len(line) {
				current := line[index]
				if quote == '"' && current == '\\' {
					index++
					if index < len(line) {
						_, escapedSize := utf8.DecodeRuneInString(line[index:])
						index += escapedSize
					}
					continue
				}
				if current == quote {
					index++
					closed = true
					break
				}
				_, currentSize := utf8.DecodeRuneInString(line[index:])
				index += currentSize
			}
			if !closed {
				return nil, fmt.Errorf("unterminated quoted token")
			}
			value, err := strconv.Unquote(line[start:index])
			if err != nil {
				return nil, fmt.Errorf("invalid quoted token: %w", err)
			}
			tokens = append(tokens, token{value: value, quoted: true})
			if index < len(line) {
				if !isGoModWhitespace(line[index]) && !strings.HasPrefix(line[index:], "//") {
					return nil, fmt.Errorf("quoted token is not delimited")
				}
			}
			continue
		}
		start := index
		for index < len(line) {
			if isGoModWhitespace(line[index]) || strings.HasPrefix(line[index:], "//") {
				break
			}
			if line[index] == '"' || line[index] == '`' {
				return nil, fmt.Errorf("quote inside unquoted token")
			}
			_, nextSize := utf8.DecodeRuneInString(line[index:])
			index += nextSize
		}
		if start == index {
			return nil, fmt.Errorf("invalid token")
		}
		tokens = append(tokens, token{value: line[start:index]})
	}
	return tokens, nil
}

func isGoModWhitespace(value byte) bool {
	return value == ' ' || value == '\t' || value == '\r' || value == '\v' || value == '\f'
}

func validModulePath(value string) bool {
	if value == "" || strings.HasPrefix(value, "/") || strings.HasSuffix(value, "/") || strings.Contains(value, "//") || strings.Contains(value, "\\") {
		return false
	}
	for _, segment := range strings.Split(value, "/") {
		if segment == "" || segment == "." || segment == ".." {
			return false
		}
		for _, r := range segment {
			if !(r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || r >= '0' && r <= '9' || strings.ContainsRune("-._~", r)) {
				return false
			}
		}
	}
	return true
}

func validGoVersion(value string) bool {
	index := 0
	if !consumeVersionNumber(value, &index, false) || index >= len(value) || value[index] != '.' {
		return false
	}
	index++
	if !consumeVersionNumber(value, &index, true) {
		return false
	}
	if index < len(value) && value[index] == '.' {
		index++
		if !consumeVersionNumber(value, &index, true) {
			return false
		}
	}
	if index < len(value) {
		start := index
		for index < len(value) && value[index] >= 'a' && value[index] <= 'z' {
			index++
		}
		if index == start {
			return false
		}
		suffixDigits := index
		for index < len(value) && value[index] >= '0' && value[index] <= '9' {
			index++
		}
		if index == suffixDigits {
			return false
		}
	}
	return index == len(value)
}

func consumeVersionNumber(value string, index *int, allowZero bool) bool {
	if *index >= len(value) || value[*index] < '0' || value[*index] > '9' {
		return false
	}
	if value[*index] == '0' {
		if !allowZero {
			return false
		}
		(*index)++
		return true
	}
	for *index < len(value) && value[*index] >= '0' && value[*index] <= '9' {
		(*index)++
	}
	return true
}

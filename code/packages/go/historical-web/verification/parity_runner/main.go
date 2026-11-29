// Command parity_runner exposes the public HWEB06 Go API to the independent
// Python parity driver through a bounded JSON-in/JSON-out interface.
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"io"
	"os"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

type inputCase struct {
	ID     string `json:"id"`
	Source string `json:"source"`
}

type errorJSON struct {
	Kind   string `json:"kind"`
	Offset int    `json:"offset"`
}

type elementJSON struct {
	Tag        string         `json:"tag"`
	Attributes map[string]any `json:"attributes"`
	Children   []any          `json:"children"`
}

type outputCase struct {
	ID    string     `json:"id"`
	Tree  []any      `json:"tree"`
	Error *errorJSON `json:"error"`
}

func convertNode(node historicalweb.Node) (any, error) {
	switch value := node.(type) {
	case historicalweb.TextNode:
		return value.Text, nil
	case historicalweb.Element:
		children := make([]any, len(value.Children))
		for index, child := range value.Children {
			converted, err := convertNode(child)
			if err != nil {
				return nil, err
			}
			children[index] = converted
		}
		attributes := make(map[string]any, len(value.Attributes))
		for key, attribute := range value.Attributes {
			if attribute == nil {
				attributes[key] = nil
			} else {
				attributes[key] = *attribute
			}
		}
		return elementJSON{Tag: value.Tag, Attributes: attributes, Children: children}, nil
	default:
		return nil, fmt.Errorf("unknown public Node type %T", node)
	}
}

func run(input inputCase) (outputCase, error) {
	tree, err := historicalweb.ParseHTML2Paragraphs1995(input.Source)
	if err != nil {
		parseError, ok := err.(*historicalweb.HTML2ParagraphsError)
		if !ok {
			return outputCase{}, fmt.Errorf("unexpected public error type %T: %w", err, err)
		}
		return outputCase{
			ID:    input.ID,
			Error: &errorJSON{Kind: string(parseError.Kind), Offset: parseError.Offset},
		}, nil
	}
	result := outputCase{ID: input.ID, Tree: make([]any, len(tree))}
	for index, node := range tree {
		converted, convertErr := convertNode(node)
		if convertErr != nil {
			return outputCase{}, convertErr
		}
		result.Tree[index] = converted
	}
	return result, nil
}

func main() {
	reader := bufio.NewReader(os.Stdin)
	data, err := io.ReadAll(io.LimitReader(reader, 32<<20))
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(2)
	}
	var inputs []inputCase
	if err := json.Unmarshal(data, &inputs); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(2)
	}
	outputs := make([]outputCase, len(inputs))
	for index, input := range inputs {
		outputs[index], err = run(input)
		if err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(2)
		}
	}
	if err := json.NewEncoder(os.Stdout).Encode(outputs); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(2)
	}
}

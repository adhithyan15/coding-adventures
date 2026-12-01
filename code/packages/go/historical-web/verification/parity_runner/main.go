// Command parity_runner exposes the public historical-web Go parsers to the
// Python parity drivers through a bounded JSON-in/JSON-out interface.
package main

import (
	"bufio"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

type inputCase struct {
	ID       string `json:"id"`
	Source   string `json:"source"`
	Profile  string `json:"profile,omitempty"`
	WireHex  string `json:"wire_hex,omitempty"`
	ValueHex string `json:"value_hex,omitempty"`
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

type http10RequestLineJSON struct {
	Method string `json:"method"`
	Target string `json:"target"`
}

type http10StatusLineJSON struct {
	StatusCode int    `json:"status_code"`
	ReasonHex  string `json:"reason_hex"`
}

type http10HeaderFieldLineJSON struct {
	NameHex  string `json:"name_hex"`
	ValueHex string `json:"value_hex"`
}

type http10HeaderBlockFieldJSON struct {
	NameHex  string `json:"name_hex"`
	ValueHex string `json:"value_hex"`
}

type http10ResponseHeadJSON struct {
	StatusCode int                          `json:"status_code"`
	ReasonHex  string                       `json:"reason_hex"`
	Headers    []http10HeaderBlockFieldJSON `json:"headers"`
}

type outputCase struct {
	ID            string                        `json:"id"`
	Tree          []any                         `json:"tree"`
	Error         *errorJSON                    `json:"error"`
	RequestLine   *http10RequestLineJSON        `json:"request_line,omitempty"`
	StatusLine    *http10StatusLineJSON         `json:"status_line,omitempty"`
	HeaderLine    *http10HeaderFieldLineJSON    `json:"header_field_line,omitempty"`
	HeaderBlock   *[]http10HeaderBlockFieldJSON `json:"header_block,omitempty"`
	ResponseHead  *http10ResponseHeadJSON       `json:"response_head,omitempty"`
	ContentLength *string                       `json:"content_length,omitempty"`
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
	if input.Profile == "http-1.0-content-length-value-1996" {
		value, err := hex.DecodeString(input.ValueHex)
		if err != nil {
			return outputCase{}, fmt.Errorf("invalid parity Content-Length hex: %w", err)
		}
		length, err := historicalweb.ParseHTTP10ContentLength(value)
		if err != nil {
			if !errors.Is(err, historicalweb.ErrInvalidHTTP10ContentLength) || length != 0 {
				return outputCase{}, fmt.Errorf("unexpected Content-Length error: %w", err)
			}
			return outputCase{ID: input.ID}, nil
		}
		decimal := fmt.Sprintf("%d", length)
		return outputCase{ID: input.ID, ContentLength: &decimal}, nil
	}
	if input.Profile == "http-1.0-response-head-1996" {
		wire, err := hex.DecodeString(input.WireHex)
		if err != nil {
			return outputCase{}, fmt.Errorf("invalid parity response-head hex: %w", err)
		}
		head, err := historicalweb.ParseHTTP10ResponseHead(wire)
		if err != nil {
			if !errors.Is(err, historicalweb.ErrInvalidHTTP10ResponseHead) {
				return outputCase{}, fmt.Errorf("unexpected response-head error: %w", err)
			}
			return outputCase{ID: input.ID}, nil
		}
		headers := make([]http10HeaderBlockFieldJSON, len(head.Headers))
		for index, field := range head.Headers {
			headers[index] = http10HeaderBlockFieldJSON{
				NameHex: hex.EncodeToString([]byte(field.Name)), ValueHex: hex.EncodeToString([]byte(field.Value)),
			}
		}
		return outputCase{ID: input.ID, ResponseHead: &http10ResponseHeadJSON{
			StatusCode: head.StatusLine.StatusCode,
			ReasonHex:  hex.EncodeToString([]byte(head.StatusLine.Reason)),
			Headers:    headers,
		}}, nil
	}
	if input.Profile == "http-1.0-header-block-1996" {
		wire, err := hex.DecodeString(input.WireHex)
		if err != nil {
			return outputCase{}, fmt.Errorf("invalid parity header-block hex: %w", err)
		}
		fields, err := historicalweb.ParseHTTP10HeaderBlock(wire)
		if err != nil {
			if !errors.Is(err, historicalweb.ErrInvalidHTTP10HeaderBlock) {
				return outputCase{}, fmt.Errorf("unexpected header-block error: %w", err)
			}
			return outputCase{ID: input.ID}, nil
		}
		result := make([]http10HeaderBlockFieldJSON, len(fields))
		for index, field := range fields {
			result[index] = http10HeaderBlockFieldJSON{
				NameHex: hex.EncodeToString([]byte(field.Name)), ValueHex: hex.EncodeToString([]byte(field.Value)),
			}
		}
		return outputCase{ID: input.ID, HeaderBlock: &result}, nil
	}
	if input.Profile == "http-1.0-header-field-line-1996" {
		wire, err := hex.DecodeString(input.WireHex)
		if err != nil {
			return outputCase{}, fmt.Errorf("invalid parity header field-line hex: %w", err)
		}
		field, err := historicalweb.ParseHTTP10HeaderFieldLine(wire)
		if err != nil {
			if !errors.Is(err, historicalweb.ErrInvalidHTTP10HeaderFieldLine) {
				return outputCase{}, fmt.Errorf("unexpected header field-line error: %w", err)
			}
			return outputCase{ID: input.ID}, nil
		}
		return outputCase{ID: input.ID, HeaderLine: &http10HeaderFieldLineJSON{NameHex: hex.EncodeToString([]byte(field.Name)), ValueHex: hex.EncodeToString([]byte(field.Value))}}, nil
	}
	if input.Profile == "http-1.0-status-line-1996" {
		wire, err := hex.DecodeString(input.WireHex)
		if err != nil {
			return outputCase{}, fmt.Errorf("invalid parity status-line hex: %w", err)
		}
		status, err := historicalweb.ParseHTTP10StatusLine(wire)
		if err != nil {
			if !errors.Is(err, historicalweb.ErrInvalidHTTP10StatusLine) {
				return outputCase{}, fmt.Errorf("unexpected status-line error: %w", err)
			}
			return outputCase{ID: input.ID}, nil
		}
		return outputCase{ID: input.ID, StatusLine: &http10StatusLineJSON{StatusCode: status.StatusCode, ReasonHex: hex.EncodeToString([]byte(status.Reason))}}, nil
	}
	if input.Profile == "http-1.0-request-line-1996" {
		wire, err := hex.DecodeString(input.WireHex)
		if err != nil {
			return outputCase{}, fmt.Errorf("invalid parity wire hex: %w", err)
		}
		request, err := historicalweb.ParseHTTP10RequestLine(wire)
		if err != nil {
			if !errors.Is(err, historicalweb.ErrInvalidHTTP10RequestLine) {
				return outputCase{}, fmt.Errorf("unexpected request-line error: %w", err)
			}
			return outputCase{ID: input.ID}, nil
		}
		return outputCase{ID: input.ID, RequestLine: &http10RequestLineJSON{Method: request.Method, Target: request.Target}}, nil
	}
	var tree []historicalweb.Node
	var err error
	switch input.Profile {
	case "", "html2-paragraphs-1995":
		tree, err = historicalweb.ParseHTML2Paragraphs1995(input.Source)
	case "html2-lists-1995":
		tree, err = historicalweb.ParseHTML2Lists1995(input.Source)
	case "html2-document-shell-1995":
		tree, err = historicalweb.ParseHTML2DocumentShell1995(input.Source)
	default:
		return outputCase{}, fmt.Errorf("unsupported parity profile %q", input.Profile)
	}
	if err != nil {
		var kind string
		var offset int
		switch parseError := err.(type) {
		case *historicalweb.HTML2ParagraphsError:
			kind, offset = string(parseError.Kind), parseError.Offset
		case *historicalweb.HTML2ListsError:
			kind, offset = string(parseError.Kind), parseError.Offset
		case *historicalweb.HTML2DocumentShellError:
			kind, offset = string(parseError.Kind), parseError.Offset
		default:
			return outputCase{}, fmt.Errorf("unexpected public error type %T: %w", err, err)
		}
		return outputCase{
			ID:    input.ID,
			Error: &errorJSON{Kind: kind, Offset: offset},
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

package historicalweb

import (
	"fmt"
	"strings"
)

// HTML2DocumentShellErrorKind names one deterministic HWEB32 refusal.
type HTML2DocumentShellErrorKind string

const (
	HTML2DocumentShellUnsupportedMarkup  HTML2DocumentShellErrorKind = "unsupported markup"
	HTML2DocumentShellTextOutsideContent HTML2DocumentShellErrorKind = "text outside TITLE or BODY"
	HTML2DocumentShellInvalidTransition  HTML2DocumentShellErrorKind = "invalid shell transition"
	HTML2DocumentShellUnclosedTitle      HTML2DocumentShellErrorKind = "TITLE is required and must close explicitly"
)

// HTML2DocumentShellError reports a profile refusal at an original-source
// byte offset. Missing or unclosed TITLE errors use len(source).
type HTML2DocumentShellError struct {
	Kind   HTML2DocumentShellErrorKind
	Offset int
}

func (e *HTML2DocumentShellError) Error() string {
	return fmt.Sprintf("%s at byte %d", e.Kind, e.Offset)
}

type html2ShellState uint8

const (
	html2ShellBeforeShell html2ShellState = iota
	html2ShellAfterHTMLStart
	html2ShellAfterHEADStart
	html2ShellInTitle
	html2ShellAfterTitle
	html2ShellAfterHEADEnd
	html2ShellInBody
	html2ShellAfterBody
	html2ShellClosed
)

type html2ShellEvent uint8

const (
	html2ShellHTMLStart html2ShellEvent = iota
	html2ShellHTMLEnd
	html2ShellHEADStart
	html2ShellHEADEnd
	html2ShellTITLEStart
	html2ShellTITLEEnd
	html2ShellBODYStart
	html2ShellBODYEnd
	html2ShellInferredBodyText
	html2ShellEOF
)

// html2ShellTransition is the finite structural relation used by the scanner.
func html2ShellTransition(state html2ShellState, event html2ShellEvent) (html2ShellState, HTML2DocumentShellErrorKind, bool) {
	if state > html2ShellClosed {
		return state, HTML2DocumentShellInvalidTransition, false
	}
	switch event {
	case html2ShellEOF:
		switch state {
		case html2ShellBeforeShell, html2ShellAfterHTMLStart, html2ShellAfterHEADStart, html2ShellInTitle:
			return state, HTML2DocumentShellUnclosedTitle, false
		default:
			return state, "", true
		}
	case html2ShellHTMLEnd:
		switch state {
		case html2ShellAfterTitle, html2ShellAfterHEADEnd, html2ShellInBody, html2ShellAfterBody:
			return html2ShellClosed, "", true
		default:
			return state, HTML2DocumentShellInvalidTransition, false
		}
	case html2ShellBODYEnd:
		switch state {
		case html2ShellAfterTitle, html2ShellAfterHEADEnd, html2ShellInBody:
			return html2ShellAfterBody, "", true
		default:
			return state, HTML2DocumentShellInvalidTransition, false
		}
	}

	switch state {
	case html2ShellBeforeShell:
		switch event {
		case html2ShellHTMLStart:
			return html2ShellAfterHTMLStart, "", true
		case html2ShellHEADStart:
			return html2ShellAfterHEADStart, "", true
		case html2ShellTITLEStart:
			return html2ShellInTitle, "", true
		}
	case html2ShellAfterHTMLStart:
		switch event {
		case html2ShellHEADStart:
			return html2ShellAfterHEADStart, "", true
		case html2ShellTITLEStart:
			return html2ShellInTitle, "", true
		}
	case html2ShellAfterHEADStart:
		switch event {
		case html2ShellTITLEStart:
			return html2ShellInTitle, "", true
		}
	case html2ShellInTitle:
		switch event {
		case html2ShellTITLEEnd:
			return html2ShellAfterTitle, "", true
		}
	case html2ShellAfterTitle, html2ShellAfterHEADEnd:
		switch event {
		case html2ShellHEADEnd:
			if state == html2ShellAfterHEADEnd {
				break
			}
			return html2ShellAfterHEADEnd, "", true
		case html2ShellBODYStart, html2ShellInferredBodyText:
			return html2ShellInBody, "", true
		}
	}
	return state, HTML2DocumentShellInvalidTransition, false
}

type html2ShellTag struct {
	event html2ShellEvent
	name  string
}

var html2ShellTags = [...]html2ShellTag{
	{event: html2ShellHTMLStart, name: "<HTML>"},
	{event: html2ShellHTMLEnd, name: "</HTML>"},
	{event: html2ShellHEADStart, name: "<HEAD>"},
	{event: html2ShellHEADEnd, name: "</HEAD>"},
	{event: html2ShellTITLEStart, name: "<TITLE>"},
	{event: html2ShellTITLEEnd, name: "</TITLE>"},
	{event: html2ShellBODYStart, name: "<BODY>"},
	{event: html2ShellBODYEnd, name: "</BODY>"},
}

func html2ShellTagAt(source string, start int) (html2ShellEvent, int, bool) {
	if start < 0 || start >= len(source) || source[start] != '<' {
		return 0, start, false
	}
	for _, tag := range html2ShellTags {
		width := len(tag.name)
		if width > len(source)-start {
			continue
		}
		if asciiEqualFold(source[start:start+width], tag.name) {
			return tag.event, start + width, true
		}
	}
	return 0, start, false
}

func html2ShellError(kind HTML2DocumentShellErrorKind, offset int) ([]Node, error) {
	return nil, &HTML2DocumentShellError{Kind: kind, Offset: offset}
}

// ParseHTML2DocumentShell1995 parses HWEB32's text-only HTML/HEAD/TITLE/BODY
// shell. Go strings are byte sequences, and diagnostics use original offsets.
func ParseHTML2DocumentShell1995(source string) ([]Node, error) {
	state := html2ShellBeforeShell
	title := &Element{Tag: "title", Attributes: make(map[string]*string), Children: make([]Node, 0)}
	body := &Element{Tag: "body", Attributes: make(map[string]*string), Children: make([]Node, 0)}
	cursor := 0

	for cursor < len(source) {
		relative := strings.IndexByte(source[cursor:], '<')
		opening := len(source)
		if relative >= 0 {
			opening = cursor + relative
		}

		text := source[cursor:opening]
		if text != "" {
			switch state {
			case html2ShellInTitle:
				html2AppendText(title, text)
			case html2ShellInBody:
				html2AppendText(body, text)
			case html2ShellAfterTitle, html2ShellAfterHEADEnd:
				firstBodyByte := 0
				for firstBodyByte < len(text) && isSpace(text[firstBodyByte]) {
					firstBodyByte++
				}
				if firstBodyByte < len(text) {
					next, kind, valid := html2ShellTransition(state, html2ShellInferredBodyText)
					if !valid {
						return html2ShellError(kind, cursor+firstBodyByte)
					}
					state = next
					html2AppendText(body, text[firstBodyByte:])
				}
			default:
				for i := 0; i < len(text); i++ {
					if !isSpace(text[i]) {
						return html2ShellError(HTML2DocumentShellTextOutsideContent, cursor+i)
					}
				}
			}
		}
		if opening == len(source) {
			break
		}

		event, end, ok := html2ShellTagAt(source, opening)
		if !ok {
			return html2ShellError(HTML2DocumentShellUnsupportedMarkup, opening)
		}
		next, kind, valid := html2ShellTransition(state, event)
		if !valid {
			return html2ShellError(kind, opening)
		}
		state = next
		cursor = end
	}

	_, kind, valid := html2ShellTransition(state, html2ShellEOF)
	if !valid {
		return html2ShellError(kind, len(source))
	}
	head := Element{
		Tag:        "head",
		Attributes: make(map[string]*string),
		Children:   []Node{*title},
	}
	root := Element{
		Tag:        "html",
		Attributes: make(map[string]*string),
		Children:   []Node{head, *body},
	}
	return []Node{root}, nil
}

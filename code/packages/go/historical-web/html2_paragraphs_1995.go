package historicalweb

import (
	"fmt"
	"strings"
)

// HTML2ParagraphsErrorKind names one deterministic refusal in the deliberately
// small HTML 2.0 paragraph profile.
type HTML2ParagraphsErrorKind string

const (
	HTML2UnsupportedMarkup      HTML2ParagraphsErrorKind = "unsupported markup"
	HTML2TextOutsideElement     HTML2ParagraphsErrorKind = "text outside P or H1"
	HTML2UnmatchedEndTag        HTML2ParagraphsErrorKind = "unmatched end tag"
	HTML2ParagraphInsideHeading HTML2ParagraphsErrorKind = "P cannot start inside H1"
	HTML2NestedHeading          HTML2ParagraphsErrorKind = "H1 elements cannot nest"
	HTML2UnclosedHeading        HTML2ParagraphsErrorKind = "H1 requires an explicit closing tag"
)

// HTML2ParagraphsError reports a profile refusal at a byte offset in the
// original Go string. EOF errors use len(source).
type HTML2ParagraphsError struct {
	Kind   HTML2ParagraphsErrorKind
	Offset int
}

func (e *HTML2ParagraphsError) Error() string {
	return fmt.Sprintf("%s at byte %d", e.Kind, e.Offset)
}

type html2Mode uint8

const (
	html2Outside html2Mode = iota
	html2Paragraph
	html2Heading
)

type html2Event uint8

const (
	html2StartParagraph html2Event = iota
	html2EndParagraph
	html2StartHeading
	html2EndHeading
	html2EndInput
)

// html2Transition is the complete state table for this profile. A P may be
// implicitly replaced or ended; an H1 may only leave through its end tag.
func html2Transition(mode html2Mode, event html2Event) (html2Mode, HTML2ParagraphsErrorKind, bool) {
	switch mode {
	case html2Outside:
		switch event {
		case html2StartParagraph:
			return html2Paragraph, "", true
		case html2StartHeading:
			return html2Heading, "", true
		case html2EndParagraph, html2EndHeading:
			return html2Outside, HTML2UnmatchedEndTag, false
		case html2EndInput:
			return html2Outside, "", true
		}
	case html2Paragraph:
		switch event {
		case html2StartParagraph:
			return html2Paragraph, "", true
		case html2StartHeading:
			return html2Heading, "", true
		case html2EndParagraph:
			return html2Outside, "", true
		case html2EndHeading:
			return html2Paragraph, HTML2UnmatchedEndTag, false
		case html2EndInput:
			return html2Outside, "", true
		}
	case html2Heading:
		switch event {
		case html2StartParagraph:
			return html2Heading, HTML2ParagraphInsideHeading, false
		case html2StartHeading:
			return html2Heading, HTML2NestedHeading, false
		case html2EndParagraph:
			return html2Heading, HTML2UnmatchedEndTag, false
		case html2EndHeading, html2EndInput:
			if event == html2EndInput {
				return html2Heading, HTML2UnclosedHeading, false
			}
			return html2Outside, "", true
		}
	}
	return mode, HTML2UnsupportedMarkup, false
}

type html2Tag struct {
	event html2Event
	name  string
	width int
}

var html2Tags = [...]html2Tag{
	{event: html2StartParagraph, name: "<P>"},
	{event: html2EndParagraph, name: "</P>"},
	{event: html2StartHeading, name: "<H1>"},
	{event: html2EndHeading, name: "</H1>"},
}

func simpleHTML2TagAt(source string, start int) (html2Event, int, bool) {
	if start < 0 || start > len(source) || start == len(source) || source[start] != '<' {
		return 0, start, false
	}
	for _, tag := range html2Tags {
		width := len(tag.name)
		// Subtraction form keeps the bounds check safe even for hostile indexes.
		if width > len(source)-start {
			continue
		}
		if asciiEqualFold(source[start:start+width], tag.name) {
			return tag.event, start + width, true
		}
	}
	return 0, start, false
}

func html2OutsideWhitespace(c byte) bool {
	return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\f'
}

func html2AppendText(element *Element, text string) {
	if text == "" {
		return
	}
	var decoded strings.Builder
	decoded.Grow(len(text))
	for i := 0; i < len(text); {
		if text[i] == '\r' && i+1 < len(text) && text[i+1] == '\n' {
			decoded.WriteByte('\n')
			i += 2
		} else if i+4 <= len(text) && text[i] == '&' && text[i+1] == 'l' && text[i+2] == 't' && text[i+3] == ';' {
			decoded.WriteByte('<')
			i += 4
		} else if i+4 <= len(text) && text[i] == '&' && text[i+1] == 'g' && text[i+2] == 't' && text[i+3] == ';' {
			decoded.WriteByte('>')
			i += 4
		} else if i+5 <= len(text) && text[i] == '&' && text[i+1] == 'a' && text[i+2] == 'm' && text[i+3] == 'p' && text[i+4] == ';' {
			decoded.WriteByte('&')
			i += 5
		} else {
			decoded.WriteByte(text[i])
			i++
		}
	}
	// The builder owns the resulting storage; no child string aliases source.
	element.Children = append(element.Children, TextNode{Text: decoded.String()})
}

func html2Finalize(roots *[]Node, active *Element) {
	if active != nil {
		// Element implements Node by value. Its children stop changing after this
		// snapshot is appended.
		*roots = append(*roots, *active)
	}
}

// ParseHTML2Paragraphs1995 parses HWEB06's text-only P/H1 HTML 2.0 slice.
// It leaves ParseHTMLTags1992's distinct 1992 recovery profile unchanged.
func ParseHTML2Paragraphs1995(source string) ([]Node, error) {
	roots := make([]Node, 0)
	mode := html2Outside
	var active *Element
	cursor := 0

	for cursor < len(source) {
		relative := strings.IndexByte(source[cursor:], '<')
		opening := len(source)
		if relative >= 0 {
			opening = cursor + relative
		}

		if active == nil {
			for i := cursor; i < opening; i++ {
				if !html2OutsideWhitespace(source[i]) {
					return nil, &HTML2ParagraphsError{Kind: HTML2TextOutsideElement, Offset: i}
				}
			}
		} else {
			html2AppendText(active, source[cursor:opening])
		}
		if opening == len(source) {
			cursor = len(source)
			break
		}

		event, end, ok := simpleHTML2TagAt(source, opening)
		if !ok {
			return nil, &HTML2ParagraphsError{Kind: HTML2UnsupportedMarkup, Offset: opening}
		}
		nextMode, kind, valid := html2Transition(mode, event)
		if !valid {
			return nil, &HTML2ParagraphsError{Kind: kind, Offset: opening}
		}

		switch event {
		case html2StartParagraph, html2StartHeading:
			html2Finalize(&roots, active) // P closes implicitly before the next block.
			tag := "p"
			if event == html2StartHeading {
				tag = "h1"
			}
			active = &Element{
				Tag:        tag,
				Attributes: make(map[string]*string),
				Children:   make([]Node, 0),
			}
		case html2EndParagraph, html2EndHeading:
			html2Finalize(&roots, active)
			active = nil
		}
		mode = nextMode
		cursor = end
	}

	_, kind, valid := html2Transition(mode, html2EndInput)
	if !valid {
		return nil, &HTML2ParagraphsError{Kind: kind, Offset: len(source)}
	}
	html2Finalize(&roots, active)
	return roots, nil
}

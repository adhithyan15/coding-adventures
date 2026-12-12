package historicalweb

import (
	"fmt"
	"strings"
)

// HTML2ListsErrorKind names one deterministic refusal in the text-only list
// profile from HWEB27.
type HTML2ListsErrorKind string

const (
	HTML2ListsUnsupportedMarkup HTML2ListsErrorKind = "unsupported markup"
	HTML2ListsTextOutsideList   HTML2ListsErrorKind = "text outside list"
	HTML2ListsTextOutsideItem   HTML2ListsErrorKind = "text outside item"
	HTML2ListsItemOutsideList   HTML2ListsErrorKind = "item outside list"
	HTML2ListsUnmatchedItemEnd  HTML2ListsErrorKind = "unmatched item end"
	HTML2ListsNestedList        HTML2ListsErrorKind = "nested list"
	HTML2ListsMismatchedListEnd HTML2ListsErrorKind = "mismatched list end"
	HTML2ListsUnmatchedListEnd  HTML2ListsErrorKind = "unmatched list end"
	HTML2ListsEmptyList         HTML2ListsErrorKind = "empty list"
	HTML2ListsMultipleRoots     HTML2ListsErrorKind = "multiple roots"
	HTML2ListsUnclosedList      HTML2ListsErrorKind = "unclosed list"
)

// HTML2ListsError reports a profile refusal at a byte offset in the original
// Go string. Missing-root and EOF errors use len(source).
type HTML2ListsError struct {
	Kind   HTML2ListsErrorKind
	Offset int
}

func (e *HTML2ListsError) Error() string {
	return fmt.Sprintf("%s at byte %d", e.Kind, e.Offset)
}

type html2ListsState uint8

const (
	html2ListsNoRoot html2ListsState = iota
	html2ListsBeforeItem
	html2ListsInItem
	html2ListsBetweenItems
	html2ListsClosed
)

type html2ListsEvent uint8

const (
	html2ListsStartUL html2ListsEvent = iota
	html2ListsEndUL
	html2ListsStartOL
	html2ListsEndOL
	html2ListsStartLI
	html2ListsEndLI
	html2ListsEOF
)

type html2ListsTag struct {
	event html2ListsEvent
	name  string
}

var html2ListsTags = [...]html2ListsTag{
	{event: html2ListsStartUL, name: "<UL>"},
	{event: html2ListsEndUL, name: "</UL>"},
	{event: html2ListsStartOL, name: "<OL>"},
	{event: html2ListsEndOL, name: "</OL>"},
	{event: html2ListsStartLI, name: "<LI>"},
	{event: html2ListsEndLI, name: "</LI>"},
}

func html2ListsTagAt(source string, start int) (html2ListsEvent, int, bool) {
	if start < 0 || start >= len(source) || source[start] != '<' {
		return 0, start, false
	}
	for _, tag := range html2ListsTags {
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

// html2ListsTransition is the complete token transition table. The root kind
// is held separately because either UL or OL may be the single root.
func html2ListsTransition(state html2ListsState, event html2ListsEvent, rootTag string) (html2ListsState, HTML2ListsErrorKind, bool) {
	switch state {
	case html2ListsNoRoot:
		switch event {
		case html2ListsStartUL, html2ListsStartOL:
			return html2ListsBeforeItem, "", true
		case html2ListsEndUL, html2ListsEndOL:
			return state, HTML2ListsUnmatchedListEnd, false
		case html2ListsStartLI, html2ListsEndLI:
			return state, HTML2ListsItemOutsideList, false
		}
	case html2ListsBeforeItem, html2ListsInItem, html2ListsBetweenItems:
		switch event {
		case html2ListsStartUL, html2ListsStartOL:
			return state, HTML2ListsNestedList, false
		case html2ListsEndUL, html2ListsEndOL:
			endTag := "ul"
			if event == html2ListsEndOL {
				endTag = "ol"
			}
			if endTag != rootTag {
				return state, HTML2ListsMismatchedListEnd, false
			}
			if state == html2ListsBeforeItem {
				return state, HTML2ListsEmptyList, false
			}
			return html2ListsClosed, "", true
		case html2ListsStartLI:
			return html2ListsInItem, "", true
		case html2ListsEndLI:
			if state != html2ListsInItem {
				return state, HTML2ListsUnmatchedItemEnd, false
			}
			return html2ListsBetweenItems, "", true
		}
	case html2ListsClosed:
		switch event {
		case html2ListsStartUL, html2ListsStartOL:
			return state, HTML2ListsMultipleRoots, false
		case html2ListsEndUL, html2ListsEndOL:
			return state, HTML2ListsUnmatchedListEnd, false
		case html2ListsStartLI, html2ListsEndLI:
			return state, HTML2ListsItemOutsideList, false
		case html2ListsEOF:
			return state, "", true
		}
	}
	return state, HTML2ListsUnclosedList, false
}

func html2ListsFinalizeItem(root *Element, item *Element) {
	if item == nil {
		return
	}
	root.Children = append(root.Children, *item)
}

func html2ListsError(kind HTML2ListsErrorKind, offset int) ([]Node, error) {
	return nil, &HTML2ListsError{Kind: kind, Offset: offset}
}

// ParseHTML2Lists1995 parses one text-only UL or OL list using HWEB27's
// deliberately narrow HTML 2.0 profile. Go strings are scanned as bytes, so
// errors use original byte offsets and item text preserves arbitrary bytes.
func ParseHTML2Lists1995(source string) ([]Node, error) {
	state := html2ListsNoRoot
	var root *Element
	var item *Element
	rootTag := ""
	cursor := 0

	for cursor < len(source) {
		relative := strings.IndexByte(source[cursor:], '<')
		opening := len(source)
		if relative >= 0 {
			opening = cursor + relative
		}

		text := source[cursor:opening]
		if text != "" {
			if state == html2ListsInItem {
				html2AppendText(item, text)
			} else {
				for i := 0; i < len(text); i++ {
					if !isSpace(text[i]) {
						kind := HTML2ListsTextOutsideList
						if root != nil && state != html2ListsClosed {
							kind = HTML2ListsTextOutsideItem
						}
						return html2ListsError(kind, cursor+i)
					}
				}
			}
		}
		if opening == len(source) {
			break
		}

		event, end, ok := html2ListsTagAt(source, opening)
		if !ok {
			return html2ListsError(HTML2ListsUnsupportedMarkup, opening)
		}
		next, kind, valid := html2ListsTransition(state, event, rootTag)
		if !valid {
			return html2ListsError(kind, opening)
		}

		switch event {
		case html2ListsStartUL, html2ListsStartOL:
			rootTag = "ul"
			if event == html2ListsStartOL {
				rootTag = "ol"
			}
			root = &Element{Tag: rootTag, Attributes: make(map[string]*string), Children: make([]Node, 0)}
		case html2ListsStartLI:
			html2ListsFinalizeItem(root, item)
			item = &Element{Tag: "li", Attributes: make(map[string]*string), Children: make([]Node, 0)}
		case html2ListsEndLI:
			html2ListsFinalizeItem(root, item)
			item = nil
		case html2ListsEndUL, html2ListsEndOL:
			html2ListsFinalizeItem(root, item)
			item = nil
		}
		state = next
		cursor = end
	}

	_, kind, valid := html2ListsTransition(state, html2ListsEOF, rootTag)
	if !valid {
		return html2ListsError(kind, len(source))
	}
	return []Node{*root}, nil
}

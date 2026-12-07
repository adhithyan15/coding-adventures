// Package storageleveldbfilename parses and formats LevelDB 1.23 file
// basenames without performing filesystem operations.
package storageleveldbfilename

import (
	"errors"
	"strconv"
	"strings"
)

type Kind uint8

const (
	Log Kind = iota + 1
	Table
	Descriptor
	Temp
	Current
	Lock
	InfoLog
)

type Variant uint8

const (
	Default Variant = iota
	LegacyTable
	OldInfoLog
)

var (
	ErrInvalidName    = errors.New("LevelDB file name: invalid basename")
	ErrInvalidNumber  = errors.New("LevelDB file name: number is inconsistent with kind")
	ErrInvalidKind    = errors.New("LevelDB file name: unknown file kind")
	ErrInvalidVariant = errors.New("LevelDB file name: variant is invalid for kind")
)

// File describes one LevelDB-owned basename. Numbered kinds use Number,
// while fixed names use zero. Variant preserves the two legacy spellings.
type File struct {
	Kind    Kind
	Number  uint64
	Variant Variant
}

// Parse recognizes one complete LevelDB basename. It accepts zero and leading
// zeroes in parsed numeric names, matching the pinned upstream parser. The
// path portion is deliberately not interpreted.
func Parse(name string) (File, error) {
	switch name {
	case "CURRENT":
		return File{Kind: Current}, nil
	case "LOCK":
		return File{Kind: Lock}, nil
	case "LOG":
		return File{Kind: InfoLog}, nil
	case "LOG.old":
		return File{Kind: InfoLog, Variant: OldInfoLog}, nil
	}

	if strings.HasPrefix(name, "MANIFEST-") {
		numberText := name[len("MANIFEST-"):]
		number, consumed, ok := parseDecimal(numberText)
		if !ok || consumed != len(numberText) {
			return File{}, ErrInvalidName
		}
		return File{Kind: Descriptor, Number: number}, nil
	}

	number, consumed, ok := parseDecimal(name)
	if !ok {
		return File{}, ErrInvalidName
	}
	suffix := name[consumed:]
	switch suffix {
	case ".log":
		return File{Kind: Log, Number: number}, nil
	case ".ldb":
		return File{Kind: Table, Number: number}, nil
	case ".sst":
		return File{Kind: Table, Number: number, Variant: LegacyTable}, nil
	case ".dbtmp":
		return File{Kind: Temp, Number: number}, nil
	default:
		return File{}, ErrInvalidName
	}
}

// Format returns the canonical basename for file. Numbered kinds require a
// positive number and use at least six ASCII digits. Fixed names require zero.
// Only Table/LegacyTable and InfoLog/OldInfoLog select alternate spellings.
func Format(file File) (string, error) {
	if !knownKind(file.Kind) {
		return "", ErrInvalidKind
	}
	if !variantMatches(file.Kind, file.Variant) {
		return "", ErrInvalidVariant
	}

	switch file.Kind {
	case Log, Table, Descriptor, Temp:
		if file.Number == 0 {
			return "", ErrInvalidNumber
		}
		padded := padNumber(file.Number)
		switch file.Kind {
		case Log:
			return padded + ".log", nil
		case Table:
			if file.Variant == LegacyTable {
				return padded + ".sst", nil
			}
			return padded + ".ldb", nil
		case Descriptor:
			return "MANIFEST-" + padded, nil
		default:
			return padded + ".dbtmp", nil
		}
	default:
		if file.Number != 0 {
			return "", ErrInvalidNumber
		}
		switch file.Kind {
		case Current:
			return "CURRENT", nil
		case Lock:
			return "LOCK", nil
		default:
			if file.Variant == OldInfoLog {
				return "LOG.old", nil
			}
			return "LOG", nil
		}
	}
}

func parseDecimal(input string) (uint64, int, bool) {
	var value uint64
	for index := 0; index < len(input); index++ {
		character := input[index]
		if character < '0' || character > '9' {
			if index == 0 {
				return 0, 0, false
			}
			return value, index, true
		}
		digit := uint64(character - '0')
		if value > ^uint64(0)/10 || (value == ^uint64(0)/10 && digit > ^uint64(0)%10) {
			return 0, 0, false
		}
		value = value*10 + digit
	}
	if len(input) == 0 {
		return 0, 0, false
	}
	return value, len(input), true
}

func padNumber(number uint64) string {
	text := strconv.FormatUint(number, 10)
	if len(text) >= 6 {
		return text
	}
	return strings.Repeat("0", 6-len(text)) + text
}

func knownKind(kind Kind) bool {
	return kind >= Log && kind <= InfoLog
}

func variantMatches(kind Kind, variant Variant) bool {
	switch variant {
	case Default:
		return true
	case LegacyTable:
		return kind == Table
	case OldInfoLog:
		return kind == InfoLog
	default:
		return false
	}
}

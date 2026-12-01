// Package ftlmetadatacheckpointfragments packs canonical checkpoint frames into
// committed 52-byte payload fragments on protected NAND metadata pages.
package ftlmetadatacheckpointfragments

import (
	"errors"

	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const (
	PayloadSize = 52
	SlotSize    = PayloadSize + 1
)

var (
	ErrFrameWidth          = errors.New("checkpoint fragments: frame width outside supported range")
	ErrPageCount           = errors.New("checkpoint fragments: page count does not match frame width")
	ErrPageWidth           = errors.New("checkpoint fragments: physical page width must be 53 bytes")
	ErrUncommittedFragment = errors.New("checkpoint fragments: fragment is not durably committed")
	ErrPadding             = errors.New("checkpoint fragments: final fragment padding must be erased")
)

// Pack validates a complete FTLC frame and returns detached payload-plus-marker
// pages. Every unused payload byte remains at the erased value 0xff.
func Pack(frame []byte) ([][SlotSize]byte, error) {
	if _, err := ftlmetadatacheckpointrecord.Decode(frame); err != nil {
		return nil, err
	}
	return packValidatedFrame(frame)
}

// PackFrame fragments an already-selected checkpoint frame without interpreting
// its codec. It accepts the same bounded widths as UnpackFrame and returns
// detached payload-plus-marker pages.
func PackFrame(frame []byte) ([][SlotSize]byte, error) {
	if err := validateFrameWidth(int64(len(frame))); err != nil {
		return nil, err
	}
	return packValidatedFrame(frame)
}

func validateFrameWidth(width int64) error {
	if width < int64(ftlmetadatacheckpointrecord.HeaderSize+ftlmetadatacheckpointrecord.ChecksumSize) || width > int64(ftlmetadatacheckpointrecord.MaxFrameSize) {
		return ErrFrameWidth
	}
	return nil
}

func packValidatedFrame(frame []byte) ([][SlotSize]byte, error) {
	count := (len(frame) + PayloadSize - 1) / PayloadSize
	pages := make([][SlotSize]byte, count)
	for i := range pages {
		for j := 0; j < PayloadSize; j++ {
			pages[i][j] = 0xff
		}
		start := i * PayloadSize
		end := start + PayloadSize
		if end > len(frame) {
			end = len(frame)
		}
		copy(pages[i][:end-start], frame[start:end])
		pages[i][PayloadSize] = 0
	}
	return pages, nil
}

// Unpack validates fragment order and physical commit state, checks erased tail
// padding, assembles a detached frame, and admits the complete FTLC codec.
func Unpack(frameBytes int64, pages []nandpageprogramcuts.PageState) ([]byte, error) {
	frame, err := UnpackFrame(frameBytes, pages)
	if err != nil {
		return nil, err
	}
	if _, err := ftlmetadatacheckpointrecord.Decode(frame); err != nil {
		return nil, err
	}
	return frame, nil
}

// UnpackFrame validates the physical fragment envelope and assembles an owned
// byte frame. The caller selects and applies the appropriate checkpoint codec.
func UnpackFrame(frameBytes int64, pages []nandpageprogramcuts.PageState) ([]byte, error) {
	if err := validateFrameWidth(frameBytes); err != nil {
		return nil, err
	}
	count := int((frameBytes + PayloadSize - 1) / PayloadSize)
	if len(pages) != count {
		return nil, ErrPageCount
	}
	for i, page := range pages {
		if len(page.Bytes) != SlotSize {
			return nil, ErrPageWidth
		}
		if !page.Programmed || page.Bytes[PayloadSize] != 0 {
			return nil, ErrUncommittedFragment
		}
		if i == count-1 {
			used := int(frameBytes) - i*PayloadSize
			for _, value := range page.Bytes[used:PayloadSize] {
				if value != 0xff {
					return nil, ErrPadding
				}
			}
		}
	}
	frame := make([]byte, int(frameBytes))
	for i, page := range pages {
		start := i * PayloadSize
		end := start + PayloadSize
		if end > len(frame) {
			end = len(frame)
		}
		copy(frame[start:end], page.Bytes[:end-start])
	}
	return frame, nil
}

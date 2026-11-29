// Package storagepageownershipcell encodes one generation-bound page ownership cell.
package storagepageownershipcell

import (
	"encoding/binary"
	"errors"

	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
)

const (
	minCellWidth int64  = 56
	maxCellWidth int64  = 65_536
	maxPageID    uint64 = 9_007_199_254_740_990
	payloadBytes        = 40
)

var (
	ErrWidth      = errors.New("ownership cell page width is invalid")
	ErrPageID     = errors.New("ownership cell relative page ID is invalid")
	ErrCellHeader = errors.New("ownership cell payload header is invalid")
	ErrCellPageID = errors.New("ownership cell belongs to a different relative page")
	ErrPadding    = errors.New("ownership cell page padding is nonzero")
)

// EncodePage emits one detached fixed-width page. The all-zero lifecycle state
// remains represented by an all-zero page, which is the unique vacancy form.
func EncodePage(width, pageID int64, state storagepagelifecycle.State) ([]byte, error) {
	if err := validateWidth(width); err != nil {
		return nil, err
	}
	if err := validatePageID(pageID); err != nil {
		return nil, err
	}
	if err := storagepagelifecycle.Validate(state); err != nil {
		return nil, err
	}
	page := make([]byte, int(width))
	if state == (storagepagelifecycle.State{}) {
		return page, nil
	}
	payload := make([]byte, payloadBytes)
	copy(payload[:4], "DBOL")
	payload[4] = 1
	payload[5] = byte(state.Phase)
	binary.LittleEndian.PutUint64(payload[8:16], uint64(pageID)+1)
	binary.LittleEndian.PutUint64(payload[16:24], state.Generation)
	binary.LittleEndian.PutUint64(payload[24:32], state.Epoch)
	binary.LittleEndian.PutUint64(payload[32:40], state.CommitLSN)
	frame, err := storagerecordframe.Encode(payload)
	if err != nil {
		return nil, err
	}
	copy(page, frame)
	return page, nil
}

// DecodePage returns the state for one expected relative page ID. Every error
// returns the zero state and preserves the specified lower-layer identity.
func DecodePage(page []byte, pageID int64) (storagepagelifecycle.State, error) {
	if err := validateWidth(int64(len(page))); err != nil {
		return storagepagelifecycle.State{}, err
	}
	if err := validatePageID(pageID); err != nil {
		return storagepagelifecycle.State{}, err
	}
	allZero := true
	for _, value := range page {
		if value != 0 {
			allZero = false
			break
		}
	}
	if allZero {
		return storagepagelifecycle.State{}, nil
	}
	payload, err := storagerecordframe.Decode(page[:minCellWidth])
	if err != nil {
		return storagepagelifecycle.State{}, err
	}
	if len(payload) != payloadBytes || string(payload[:4]) != "DBOL" || payload[4] != 1 || payload[5] == 0 || payload[6] != 0 || payload[7] != 0 {
		return storagepagelifecycle.State{}, ErrCellHeader
	}
	if binary.LittleEndian.Uint64(payload[8:16]) != uint64(pageID)+1 {
		return storagepagelifecycle.State{}, ErrCellPageID
	}
	state := storagepagelifecycle.State{
		Phase:      storagepagelifecycle.Phase(payload[5]),
		Generation: binary.LittleEndian.Uint64(payload[16:24]),
		Epoch:      binary.LittleEndian.Uint64(payload[24:32]),
		CommitLSN:  binary.LittleEndian.Uint64(payload[32:40]),
	}
	if err := storagepagelifecycle.Validate(state); err != nil {
		return storagepagelifecycle.State{}, err
	}
	for _, value := range page[minCellWidth:] {
		if value != 0 {
			return storagepagelifecycle.State{}, ErrPadding
		}
	}
	return state, nil
}

func validateWidth(width int64) error {
	if width < minCellWidth || width > maxCellWidth {
		return ErrWidth
	}
	return nil
}

func validatePageID(pageID int64) error {
	if pageID < 0 || uint64(pageID) > maxPageID {
		return ErrPageID
	}
	return nil
}

package neuralframework

import "math/bits"

const (
	dropoutDrawIncrement uint64 = 0x9e3779b97f4a7c15
	dropoutWordDomain    uint64 = 1 << 32
)

// MaskError identifies a refused dropout mask interval.
type MaskError string

func (err MaskError) Error() string { return string(err) }

const (
	// ErrMaskThreshold reports a threshold outside the upper-word domain.
	ErrMaskThreshold MaskError = "drop threshold must be at most 2^32"
	// ErrMaskCursorOverflow reports an exclusive draw cursor outside uint64.
	ErrMaskCursorOverflow MaskError = "exclusive dropout draw cursor exceeds uint64"
)

// WriteDropoutMask fills mask with canonical keep bytes and returns the
// exclusive next draw. Draw indices start at zero. A SplitMix64 word's upper
// 32 bits strictly below dropThreshold write 0; remaining values write 1.
//
// A threshold above 2^32 or an overflowing exclusive draw cursor returns the
// original firstDraw and leaves mask untouched. The caller owns the cursor
// and any scaling applied to kept lanes.
func WriteDropoutMask(seed, firstDraw, dropThreshold uint64, mask []byte) (uint64, error) {
	if dropThreshold > dropoutWordDomain {
		return firstDraw, ErrMaskThreshold
	}
	nextDraw, carry := bits.Add64(firstDraw, uint64(len(mask)), 0)
	if carry != 0 {
		return firstDraw, ErrMaskCursorOverflow
	}

	// Reconstruct the state before the first requested draw. Each unsigned
	// operation here wraps modulo 2^64, separately from the checked cursor.
	state := seed + firstDraw*dropoutDrawIncrement
	for index := range mask {
		state += dropoutDrawIncrement
		keep := byte(0)
		if dropoutMix(state)>>32 >= dropThreshold {
			keep = 1
		}
		mask[index] = keep
	}
	return nextDraw, nil
}

func dropoutMix(state uint64) uint64 {
	mixed := (state ^ (state >> 30)) * 0xbf58476d1ce4e5b9
	mixed = (mixed ^ (mixed >> 27)) * 0x94d049bb133111eb
	return mixed ^ (mixed >> 31)
}

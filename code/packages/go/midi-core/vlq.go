package midicore

// Strict 4-byte MIDI Variable-Length Quantity (VLQ) codec (DAW03).
//
// Standard MIDI Files encode delta-times and SysEx/Meta chunk lengths as
// big-endian 7-bit groups where bit 7 (0x80) signals continuation and the final
// byte has bit 7 cleared. A valid SMF VLQ is 1..=4 bytes long and encodes an
// unsigned 28-bit integer in [0, 0x0FFF_FFFF]:
//
//   1 byte : 0xxxxxxx                                     (0 ..= 127)
//   2 bytes: 1xxxxxxx 0xxxxxxx                            (128 ..= 16_383)
//   3 bytes: 1xxxxxxx 1xxxxxxx 0xxxxxxx                   (16_384 ..= 2_097_151)
//   4 bytes: 1xxxxxxx 1xxxxxxx 1xxxxxxx 0xxxxxxx          (2_097_152 ..= 268_435_455)
//
// Why cap at 4 bytes and 28 bits?
// A hostile SMF stream could feed an arbitrarily long chain of 0x80..0x80
// bytes to spin a naive decoder or overflow a 32-bit accumulator (CWE-835,
// CWE-190). Bounding the loop strictly to MaxVLQBytes = 4 stops runaway
// continuation chains in O(1) time.

// VlqDecoded holds the decoded 28-bit value and byte count consumed by DecodeVLQChecked.
type VlqDecoded struct {
	// Value is the decoded unsigned 28-bit value (0..=0x0FFF_FFFF).
	Value uint32
	// Consumed is the number of input bytes consumed (1..=4).
	Consumed uint8
}

// EncodeVLQ encodes a 28-bit unsigned integer into a canonical 1..=4 byte MIDI VLQ slice.
func EncodeVLQ(value uint32) ([]byte, error) {
	out := make([]byte, 0, MaxVLQBytes)
	if _, err := EncodeVLQInto(value, &out); err != nil {
		return nil, err
	}
	return out, nil
}

// EncodeVLQInto appends a canonical 1..=4 byte MIDI VLQ encoding of value to *out.
// Returns the number of bytes written (1..=4) without mutating *out on error.
func EncodeVLQInto(value uint32, out *[]byte) (int, error) {
	if out == nil {
		return 0, errInvalidParameter("out", "output slice pointer must not be nil")
	}
	if value > MaxVLQValue {
		return 0, errVLQOverflow(value)
	}
	var buf [MaxVLQBytes]byte
	var length int
	switch {
	case value < 0x80:
		buf[0] = byte(value)
		length = 1
	case value < 0x4000:
		buf[0] = byte((value>>7)&0x7F) | 0x80
		buf[1] = byte(value) & 0x7F
		length = 2
	case value < 0x20_0000:
		buf[0] = byte((value>>14)&0x7F) | 0x80
		buf[1] = byte((value>>7)&0x7F) | 0x80
		buf[2] = byte(value) & 0x7F
		length = 3
	default:
		buf[0] = byte((value>>21)&0x7F) | 0x80
		buf[1] = byte((value>>14)&0x7F) | 0x80
		buf[2] = byte((value>>7)&0x7F) | 0x80
		buf[3] = byte(value) & 0x7F
		length = 4
	}
	*out = append(*out, buf[:length]...)
	return length, nil
}

// DecodeVLQ decodes a strict 1..=4 byte MIDI VLQ from the start of input.
// Returns (value, bytesConsumed). Rejects empty or truncated streams with
// ErrKindUnexpectedEOF and >4-byte continuation chains with ErrKindVLQTooLong.
func DecodeVLQ(input []byte) (uint32, int, error) {
	limit := min(len(input), MaxVLQBytes)
	var value uint32
	for idx := range limit {
		b := input[idx]
		value = (value << 7) | uint32(b&0x7F)
		if (b & 0x80) == 0 {
			return value, idx + 1, nil
		}
		if idx+1 == MaxVLQBytes {
			return 0, 0, errVLQTooLong()
		}
	}
	return 0, 0, errUnexpectedEOF("VLQ")
}

// DecodeVLQChecked decodes a strict 1..=4 byte MIDI VLQ into VlqDecoded (Warrant-bound API).
func DecodeVLQChecked(input []byte) (VlqDecoded, error) {
	value, consumed, err := DecodeVLQ(input)
	if err != nil {
		return VlqDecoded{}, err
	}
	return VlqDecoded{
		Value:    value,
		Consumed: uint8(consumed),
	}, nil
}

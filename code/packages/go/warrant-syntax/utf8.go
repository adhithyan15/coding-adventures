package warrantsyntax

// ─────────────────────────────────────────────────────────────────────────────
// Finding the first invalid UTF-8
//
// Go's unicode/utf8 can say *that* bytes are invalid, but every invalid byte it
// reports is one byte wide. A diagnostic should instead cover the whole broken
// sequence, the way the Unicode standard's "maximal subpart" practice (and
// Rust's Utf8Error) describes it. So we walk the bytes ourselves.
//
// Well-formed UTF-8 (Unicode Table 3-7). The second byte's range depends on
// the first byte, which is what rules out overlong forms (C0, C1, E0 80..9F,
// F0 80..8F), surrogates (ED A0..BF) and code points past U+10FFFF (F4 90..):
//
//	first    second   third    fourth
//	00..7F
//	C2..DF   80..BF
//	E0       A0..BF   80..BF
//	E1..EC   80..BF   80..BF
//	ED       80..9F   80..BF
//	EE..EF   80..BF   80..BF
//	F0       90..BF   80..BF   80..BF
//	F1..F3   80..BF   80..BF   80..BF
//	F4       80..8F   80..BF   80..BF
//
// When a sequence breaks, the reported range is:
//
//   - a bad first byte: that one byte;
//   - a bad later byte: the good bytes before it (it starts the next
//     sequence, so it is not part of this error); and
//   - input that ends mid-sequence: everything up to the end.
//
// Examples:
//
//	"a\xFFb"       → [1, 2)   FF can never start a sequence
//	"\xE2\x82"     → [0, 2)   truncated: the input ended
//	"\xE2\x82A"    → [0, 2)   A cannot continue E2 82
//	"\xED\xA0\x80" → [0, 1)   ED A0 would encode a surrogate
// ─────────────────────────────────────────────────────────────────────────────

// firstInvalidUTF8 returns ok=true for valid UTF-8, or the range of the first
// broken sequence.
func firstInvalidUTF8(b []byte) (start, end int, ok bool) {
	i := 0
	for i < len(b) {
		first := b[i]
		if first < 0x80 {
			i++
			continue
		}
		// width is the sequence length; lo and hi bound the second byte.
		var width int
		lo, hi := byte(0x80), byte(0xBF)
		switch {
		case first >= 0xC2 && first <= 0xDF:
			width = 2
		case first == 0xE0:
			width, lo = 3, 0xA0
		case first >= 0xE1 && first <= 0xEC, first == 0xEE, first == 0xEF:
			width = 3
		case first == 0xED:
			width, hi = 3, 0x9F
		case first == 0xF0:
			width, lo = 4, 0x90
		case first >= 0xF1 && first <= 0xF3:
			width = 4
		case first == 0xF4:
			width, hi = 4, 0x8F
		default:
			return i, i + 1, false
		}
		for k := 1; k < width; k++ {
			if i+k >= len(b) {
				return i, len(b), false
			}
			c := b[i+k]
			if k == 1 && (c < lo || c > hi) || k > 1 && (c < 0x80 || c > 0xBF) {
				return i, i + k, false
			}
		}
		i += width
	}
	return 0, 0, true
}

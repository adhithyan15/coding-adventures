package key

import (
	"encoding/hex"
	"errors"
	"fmt"
	"io/fs"
	"math"
	"testing"
)

// TestMessagesMatchTheFmtOutput: every message is byte-for-byte what the fmt
// call it replaced wrote.  The expected values come from those very fmt
// calls (fmt is fine in tests: the ratchet counts only non-test files), over
// empty, quoted, multi-line and extreme values.
func TestMessagesMatchTheFmtOutput(t *testing.T) {
	names := []string{"", "plain", `quo"te`, `back\slash`, "two\nlines", "tab\there", "\x00\x7f", "ünï", "\xff\xfe", "\u2028", "50%d %w"}
	cause := errors.New(`cause "with" quotes`)
	check := func(got, want string) {
		t.Helper()
		if got != want {
			t.Errorf("got  %q\nwant %q", got, want)
		}
	}

	for _, n := range names {
		check(errNotRegular(n).Error(), fmt.Errorf("%s: not a regular file", n).Error())
		check(errDoesNotTake(n, n+"x").Error(), fmt.Errorf("%s does not take %s", n, n+"x").Error())
		check(errUnknownKind(n).Error(), fmt.Errorf("unknown digest kind %q", n).Error())
		check(wrap(n, cause).Error(), fmt.Errorf("%s: %w", n, cause).Error())
		for _, k := range []int{0, 1, 31, 33, -1, math.MaxInt, math.MinInt} {
			check(errNot32(n, k).Error(), fmt.Errorf("%s must be exactly 32 bytes, got %d", n, k).Error())
			check(lineEntryCount(n, k, k+1), fmt.Sprintf("strong_consumed %s: %d entries, want %d", n, k, k+1))
		}

		for _, kind := range []string{"valid", "invalid", "digest", "strong_consumed", "refused_entries"} {
			check(line(kind+" ", n, msgEmptyError), fmt.Sprintf("%s %s: empty \"error\" field", kind, n))
			check(line(kind+" ", n, msgAccepted), fmt.Sprintf("%s %s: accepted but must be refused", kind, n))
			check(lineErr(kind+" ", n, cause), fmt.Sprintf("%s %s: %v", kind, n, cause))
			check(lineUnexpected(kind+" ", n, cause), fmt.Sprintf("%s %s: unexpected error: %v", kind, n, cause))
			check(lineErrorLacks(kind+" ", n, cause, n), fmt.Sprintf("%s %s: error %q does not contain %q", kind, n, cause, n))
		}
		check(lineMismatch(msgKindValid, n, msgPreimageMismatch, "ab", n),
			fmt.Sprintf("valid %s: preimage mismatch\n  got  %s\n  want %s", n, "ab", n))
		check(lineKeyMismatch(n, "ab", n), fmt.Sprintf("valid %s: key mismatch: got %s want %s", n, "ab", n))

		var d [32]byte
		d[0], d[31] = 0xff, 0x01
		check(lineMismatch(msgKindDigest, n, msgMismatch, hex.EncodeToString(d[:]), n),
			fmt.Sprintf("digest %s: mismatch\n  got  %x\n  want %s", n, d, n))

		for _, key := range [][]byte{nil, {}, {0x00, 0xab}, d[:]} {
			c := Consumed{Target: n, Phase: n + "p", Key: key}
			check(lineEntry(n, 7, c, n+"t", n+"q", "cd"),
				fmt.Sprintf("strong_consumed %s: entry %d is (%s, %s, %x), want (%s, %s, %s)",
					n, 7, c.Target, c.Phase, c.Key, n+"t", n+"q", "cd"))
		}
	}

	for _, limit := range []int64{0, 1, 16 << 20, math.MaxInt64, math.MinInt64} {
		check(errInputTooLarge(limit).Error(), fmt.Errorf("input larger than %d bytes", limit).Error())
	}
	for _, v := range []uint64{0, 1, 2, math.MaxUint64} {
		check(errSchemaVersion(v, SchemaVersion).Error(),
			fmt.Errorf("vector file schema_version %d, want %d", v, SchemaVersion).Error())
	}
	check(msgExecRange, fmt.Errorf("exec must be 0 or 1").Error())
}

// TestWrapKeepsTheCause: wrap, like %w, leaves the cause reachable.
func TestWrapKeepsTheCause(t *testing.T) {
	err := wrap(msgDigestHex, fs.ErrNotExist)
	if !errors.Is(err, fs.ErrNotExist) {
		t.Fatal("errors.Is does not reach the wrapped cause")
	}
	if errors.Unwrap(err) != fs.ErrNotExist {
		t.Fatal("Unwrap does not return the cause")
	}
	var hexErr hex.InvalidByteError
	_, decodeErr := hex.DecodeString("zz")
	if !errors.As(wrap(msgKeyHex, decodeErr), &hexErr) {
		t.Fatal("errors.As does not reach the decoder's error")
	}
}

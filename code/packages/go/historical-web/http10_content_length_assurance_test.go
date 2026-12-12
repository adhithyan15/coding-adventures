package historicalweb_test

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"errors"
	"math/big"
	"math/rand"
	"os"
	"testing"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

const http10ContentLengthProfile = "http-1.0-content-length-value-1996"

type http10ContentLengthFixture struct {
	Format   string `json:"format"`
	Profile  string `json:"profile"`
	Positive []struct {
		ID              string `json:"id"`
		ValueHex        string `json:"value_hex"`
		ExpectedDecimal string `json:"expected_decimal"`
	} `json:"positive"`
	Negative []struct {
		ID       string `json:"id"`
		ValueHex string `json:"value_hex"`
	} `json:"negative"`
}

type http10ContentLengthOracleResult struct {
	value int64
	valid bool
}

func loadHTTP10ContentLengthFixture(t *testing.T) http10ContentLengthFixture {
	t.Helper()
	data, err := os.ReadFile("../../../specs/fixtures/historical-web-http10-content-length-v1/vectors.json")
	if err != nil {
		t.Fatal(err)
	}
	var fixture http10ContentLengthFixture
	if err := json.Unmarshal(data, &fixture); err != nil {
		t.Fatal(err)
	}
	if fixture.Format != "historical-web-http10-content-length-v1" || fixture.Profile != http10ContentLengthProfile || len(fixture.Positive) != 10 || len(fixture.Negative) != 17 {
		t.Fatalf("unexpected HWEB38 fixture: format=%q profile=%q positive=%d negative=%d", fixture.Format, fixture.Profile, len(fixture.Positive), len(fixture.Negative))
	}
	return fixture
}

func decodeHTTP10ContentLengthHex(t *testing.T, encoded string) []byte {
	t.Helper()
	value, err := hex.DecodeString(encoded)
	if err != nil {
		t.Fatalf("invalid fixture hex %q: %v", encoded, err)
	}
	return value
}

// Oracle uses byte trimming, lexical range comparison, and big.Int's decimal
// conversion, independently of the parser's per-byte bounded accumulator.
func http10ContentLengthGrammarOracle(input []byte) http10ContentLengthOracleResult {
	decimal := bytes.Trim(input, " \t")
	if len(decimal) == 0 {
		return http10ContentLengthOracleResult{}
	}
	for _, octet := range decimal {
		if octet < '0' || octet > '9' {
			return http10ContentLengthOracleResult{}
		}
	}
	// Leading zeroes do not affect the value. Bound the remaining decimal
	// spelling lexically before constructing an independent arbitrary integer.
	decimal = bytes.TrimLeft(decimal, "0")
	if len(decimal) == 0 {
		decimal = []byte("0")
	}
	maxText := []byte("9223372036854775807")
	if len(decimal) > len(maxText) || (len(decimal) == len(maxText) && bytes.Compare(decimal, maxText) > 0) {
		return http10ContentLengthOracleResult{}
	}
	value, ok := new(big.Int).SetString(string(decimal), 10)
	if !ok {
		return http10ContentLengthOracleResult{}
	}
	return http10ContentLengthOracleResult{value: value.Int64(), valid: true}
}

func checkHTTP10ContentLength(t *testing.T, input []byte) {
	t.Helper()
	before := bytes.Clone(input)
	want := http10ContentLengthGrammarOracle(input)
	got, err := historicalweb.ParseHTTP10ContentLength(input)
	if !want.valid {
		if !errors.Is(err, historicalweb.ErrInvalidHTTP10ContentLength) || got != 0 {
			t.Fatalf("invalid % x returned %d, %v", input, got, err)
		}
	} else if err != nil || got != want.value {
		t.Fatalf("% x returned %d, %v; oracle wants %d", input, got, err, want.value)
	}
	if !bytes.Equal(input, before) {
		t.Fatalf("parser mutated input % x into % x", before, input)
	}
}

func TestHTTP10ContentLengthReplaysSharedHWEB38Vectors(t *testing.T) {
	fixture := loadHTTP10ContentLengthFixture(t)
	for _, vector := range fixture.Positive {
		t.Run("positive/"+vector.ID, func(t *testing.T) {
			input := decodeHTTP10ContentLengthHex(t, vector.ValueHex)
			got, err := historicalweb.ParseHTTP10ContentLength(input)
			if err != nil || big.NewInt(got).String() != vector.ExpectedDecimal {
				t.Fatalf("parse returned %d, %v; want %s", got, err, vector.ExpectedDecimal)
			}
			checkHTTP10ContentLength(t, input)
		})
	}
	for _, vector := range fixture.Negative {
		t.Run("negative/"+vector.ID, func(t *testing.T) {
			input := decodeHTTP10ContentLengthHex(t, vector.ValueHex)
			if http10ContentLengthGrammarOracle(input).valid {
				t.Fatalf("negative fixture %q is accepted by the independent oracle", vector.ID)
			}
			checkHTTP10ContentLength(t, input)
		})
	}
}

func TestHTTP10ContentLengthEveryOctetAndShortPair(t *testing.T) {
	checked, accepted := 0, 0
	for octet := 0; octet < 256; octet++ {
		input := []byte{byte(octet)}
		checkHTTP10ContentLength(t, input)
		checked++
		if octet >= '0' && octet <= '9' {
			accepted++
		}
		checkHTTP10ContentLength(t, []byte{'1', byte(octet)})
		checkHTTP10ContentLength(t, []byte{byte(octet), '1'})
		checked += 2
	}
	if checked != 768 || accepted != 10 {
		t.Fatalf("octet domain checked=%d accepted single octets=%d", checked, accepted)
	}
	for first := 0; first < 256; first++ {
		for second := 0; second < 256; second++ {
			checkHTTP10ContentLength(t, []byte{byte(first), byte(second)})
		}
	}
}

func TestHTTP10ContentLengthAllDigitWordsThroughLengthFour(t *testing.T) {
	checked, accepted := 0, 0
	word := make([]byte, 4)
	for length := 1; length <= len(word); length++ {
		var visit func(int)
		visit = func(position int) {
			if position == length {
				checkHTTP10ContentLength(t, word[:length])
				checked++
				if http10ContentLengthGrammarOracle(word[:length]).valid {
					accepted++
				}
				return
			}
			for digit := byte('0'); digit <= '9'; digit++ {
				word[position] = digit
				visit(position + 1)
			}
		}
		visit(0)
	}
	if checked != 11110 || accepted != checked {
		t.Fatalf("digit words checked=%d accepted=%d", checked, accepted)
	}
}

func TestHTTP10ContentLengthLimitBoundariesAndLongZeros(t *testing.T) {
	for _, input := range [][]byte{
		[]byte("9223372036854775806"), []byte("9223372036854775807"),
		[]byte("9223372036854775808"), []byte("099223372036854775807"),
		bytes.Repeat([]byte{'0'}, 100_000),
		append(bytes.Repeat([]byte{'0'}, 20_000), []byte("9223372036854775807")...),
		bytes.Repeat([]byte{'9'}, 100_000),
	} {
		checkHTTP10ContentLength(t, input)
	}
}

func TestHTTP10ContentLengthSeededRawProperty(t *testing.T) {
	rng := rand.New(rand.NewSource(0x19961039))
	for caseIndex := 0; caseIndex < 4096; caseIndex++ {
		length := rng.Intn(129)
		input := make([]byte, length)
		if _, err := rng.Read(input); err != nil {
			t.Fatal(err)
		}
		checkHTTP10ContentLength(t, input)
	}
}

func FuzzHTTP10ContentLengthRawValue(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("0"), []byte(" 09\t"), []byte("9223372036854775807"),
		[]byte("9223372036854775808"), []byte("1 2"), []byte("1\t2"),
		[]byte("+1"), {}, {0xff, '1'}, bytes.Repeat([]byte{'0'}, 128),
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 8192 {
			t.Skip()
		}
		checkHTTP10ContentLength(t, input)
	})
}

func FuzzHTTP10ContentLengthDigitConstruction(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 0, 1, 2, 3}, {2, 9, 9, 9}, {3, 8, 7, 6}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 256 {
			t.Skip()
		}
		if len(data) == 0 {
			checkHTTP10ContentLength(t, nil)
			return
		}
		prefix, suffix := []byte(" "), []byte("\t ")
		if data[0]&1 != 0 {
			prefix = []byte("\t ")
		}
		if data[0]&2 == 0 {
			suffix = nil
		}
		digits := make([]byte, len(data)-1)
		for index, octet := range data[1:] {
			digits[index] = '0' + octet%10
		}
		if len(digits) > 0 && data[0]&4 != 0 {
			digits[len(digits)/2] = 'x'
		}
		input := append(bytes.Clone(prefix), digits...)
		input = append(input, suffix...)
		checkHTTP10ContentLength(t, input)
	})
}

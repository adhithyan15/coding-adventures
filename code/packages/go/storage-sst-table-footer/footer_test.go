package storagessttablefooter

import (
	"bytes"
	_ "embed"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"math"
	"math/rand"
	"strconv"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
)

//go:embed testdata/footer_vectors.json
var portableVectors []byte

type footerVector struct {
	MetaOffset  string `json:"meta_offset"`
	MetaSize    string `json:"meta_size"`
	IndexOffset string `json:"index_offset"`
	IndexSize   string `json:"index_size"`
	Wire        string `json:"wire"`
}

func TestPortableGoldenFooterVectors(t *testing.T) {
	var vectors []footerVector
	if err := json.Unmarshal(portableVectors, &vectors); err != nil {
		t.Fatal(err)
	}
	for _, vector := range vectors {
		metaOffset := parseDecimal(t, vector.MetaOffset)
		metaSize := parseDecimal(t, vector.MetaSize)
		indexOffset := parseDecimal(t, vector.IndexOffset)
		indexSize := parseDecimal(t, vector.IndexSize)
		want, err := hex.DecodeString(vector.Wire)
		if err != nil {
			t.Fatal(err)
		}
		footer := Footer{
			Metaindex: storagesstblockhandle.Handle{Offset: metaOffset, Size: metaSize},
			Index:     storagesstblockhandle.Handle{Offset: indexOffset, Size: indexSize},
		}
		got, err := Encode(footer)
		if err != nil || !bytes.Equal(got, want) {
			t.Fatalf("Encode(%+v) = %x, %v, want %x", footer, got, err, want)
		}
		decoded, err := Decode(want)
		if err != nil || decoded != footer {
			t.Fatalf("Decode(%x) = %+v, %v, want %+v", want, decoded, err, footer)
		}
	}
}

func TestFooterExactPaddingAndNoPaddingMaximumHandles(t *testing.T) {
	max := storagesstblockhandle.Handle{Offset: math.MaxUint64 - 1, Size: math.MaxUint64 - 1}
	footer := Footer{Metaindex: max, Index: max}
	encoded, err := Encode(footer)
	if err != nil || len(encoded) != FooterSize {
		t.Fatalf("maximum footer len=%d err=%v", len(encoded), err)
	}
	if binary.LittleEndian.Uint64(encoded[40:]) != TableMagic {
		t.Fatal("maximum footer magic mismatch")
	}
	if decoded, err := Decode(encoded); err != nil || decoded != footer {
		t.Fatalf("maximum footer decode=%+v err=%v", decoded, err)
	}
	if _, err := Encode(Footer{
		Metaindex: storagesstblockhandle.Handle{Offset: 1, Size: 2},
		Index:     storagesstblockhandle.Handle{Offset: 3, Size: 4},
	}); err != nil {
		t.Fatal(err)
	}
}

func TestFooterLengthMagicPaddingAndLowerFieldErrors(t *testing.T) {
	valid, err := Encode(Footer{})
	if err != nil {
		t.Fatal(err)
	}
	for _, length := range []int{0, FooterSize - 1, FooterSize + 1} {
		if decoded, err := Decode(make([]byte, length)); !errors.Is(err, ErrInvalidFooterLength) || decoded != (Footer{}) {
			t.Errorf("Decode(%d bytes) = %+v, %v", length, decoded, err)
		}
	}
	for index := 40; index < FooterSize; index++ {
		changed := bytes.Clone(valid)
		changed[index] ^= 1
		if decoded, err := Decode(changed); !errors.Is(err, ErrInvalidMagic) || decoded != (Footer{}) {
			t.Errorf("magic byte %d = %+v, %v", index, decoded, err)
		}
	}
	for index := 4; index < handleRegionSize; index++ {
		changed := bytes.Clone(valid)
		changed[index] = 1
		if decoded, err := Decode(changed); !errors.Is(err, ErrNonzeroPadding) || decoded != (Footer{}) {
			t.Errorf("padding byte %d = %+v, %v", index, decoded, err)
		}
	}

	for field, footer := range map[string]Footer{
		"metaindex": {Metaindex: storagesstblockhandle.Handle{Offset: storagesstblockhandle.Unset, Size: 0}},
		"index":     {Index: storagesstblockhandle.Handle{Offset: 0, Size: storagesstblockhandle.Unset}},
	} {
		if encoded, err := Encode(footer); !errors.Is(err, storagesstblockhandle.ErrUnsetField) || encoded != nil {
			t.Errorf("Encode unset %s = %x, %v", field, encoded, err)
		} else if !strings.Contains(err.Error(), field+" handle") {
			t.Errorf("Encode unset %s lost field context: %v", field, err)
		}
	}
	unsetMeta := make([]byte, FooterSize)
	copy(unsetMeta, referenceUvarint(storagesstblockhandle.Unset))
	unsetMeta[10] = 0
	binary.LittleEndian.PutUint64(unsetMeta[40:], TableMagic)
	if decoded, err := Decode(unsetMeta); !errors.Is(err, storagesstblockhandle.ErrUnsetField) || decoded != (Footer{}) {
		t.Fatalf("unset metaindex = %+v, %v", decoded, err)
	} else if !strings.Contains(err.Error(), "metaindex handle") {
		t.Fatalf("unset metaindex lost context: %v", err)
	}
	unsetIndex := make([]byte, FooterSize)
	copy(unsetIndex, []byte{0, 0})
	copy(unsetIndex[2:], referenceUvarint(storagesstblockhandle.Unset))
	unsetIndex[12] = 0
	binary.LittleEndian.PutUint64(unsetIndex[40:], TableMagic)
	if decoded, err := Decode(unsetIndex); !errors.Is(err, storagesstblockhandle.ErrUnsetField) || decoded != (Footer{}) {
		t.Fatalf("unset index = %+v, %v", decoded, err)
	} else if !strings.Contains(err.Error(), "index handle") {
		t.Fatalf("unset index lost context: %v", err)
	}

	badMeta := make([]byte, FooterSize)
	copy(badMeta, bytes.Repeat([]byte{0x80}, 10))
	binary.LittleEndian.PutUint64(badMeta[40:], TableMagic)
	if decoded, err := Decode(badMeta); !errors.Is(err, storagesstblockhandle.ErrOverflow) || decoded != (Footer{}) {
		t.Fatalf("overflow meta handle = %+v, %v", decoded, err)
	}
	badIndex := make([]byte, FooterSize)
	copy(badIndex, []byte{0, 0})
	copy(badIndex[2:], []byte{0x80, 0x00})
	binary.LittleEndian.PutUint64(badIndex[40:], TableMagic)
	if decoded, err := Decode(badIndex); !errors.Is(err, storagesstblockhandle.ErrNoncanonical) || decoded != (Footer{}) {
		t.Fatalf("noncanonical index = %+v, %v", decoded, err)
	}
}

func TestFooterMagicPrecedesHandlesAndPaddingFollowsHandles(t *testing.T) {
	bad := make([]byte, FooterSize)
	copy(bad, bytes.Repeat([]byte{0x80}, 10))
	if decoded, err := Decode(bad); !errors.Is(err, ErrInvalidMagic) || decoded != (Footer{}) {
		t.Fatalf("magic precedence = %+v, %v", decoded, err)
	}
}

func FuzzFooterRoundTrip(f *testing.F) {
	f.Add(uint64(0), uint64(0), uint64(1), uint64(2))
	f.Add(uint64(math.MaxUint64-1), uint64(math.MaxUint64-1), uint64(128), uint64(16_384))
	f.Fuzz(func(t *testing.T, mo, ms, io, is uint64) {
		if mo == storagesstblockhandle.Unset || ms == storagesstblockhandle.Unset || io == storagesstblockhandle.Unset || is == storagesstblockhandle.Unset {
			t.Skip()
		}
		footer := Footer{
			Metaindex: storagesstblockhandle.Handle{Offset: mo, Size: ms},
			Index:     storagesstblockhandle.Handle{Offset: io, Size: is},
		}
		encoded, err := Encode(footer)
		if err != nil {
			t.Fatal(err)
		}
		decoded, err := Decode(encoded)
		if err != nil || decoded != footer {
			t.Fatalf("round trip = %+v, %v", decoded, err)
		}
	})
}

func TestBoundedGeneratedFooterMatchesIndependentModel(t *testing.T) {
	rng := rand.New(rand.NewSource(0x21f07))
	for range 4096 {
		values := [4]uint64{rng.Uint64(), rng.Uint64(), rng.Uint64(), rng.Uint64()}
		for index := range values {
			if values[index] == storagesstblockhandle.Unset {
				values[index]--
			}
		}
		footer := Footer{
			Metaindex: storagesstblockhandle.Handle{Offset: values[0], Size: values[1]},
			Index:     storagesstblockhandle.Handle{Offset: values[2], Size: values[3]},
		}
		encoded, err := Encode(footer)
		if err != nil {
			t.Fatal(err)
		}
		if want := referenceFooter(values); !bytes.Equal(encoded, want) {
			t.Fatalf("generated footer %+v differs from independent model", footer)
		}
	}
}

func parseDecimal(t *testing.T, value string) uint64 {
	t.Helper()
	parsed, err := strconv.ParseUint(value, 10, 64)
	if err != nil {
		t.Fatal(err)
	}
	return parsed
}

func referenceFooter(values [4]uint64) []byte {
	encoded := make([]byte, 0, FooterSize)
	for _, value := range values {
		encoded = append(encoded, referenceUvarint(value)...)
	}
	encoded = append(encoded, make([]byte, handleRegionSize-len(encoded))...)
	var magic [8]byte
	binary.LittleEndian.PutUint64(magic[:], TableMagic)
	return append(encoded, magic[:]...)
}

func referenceUvarint(value uint64) []byte {
	var encoded []byte
	for value >= 0x80 {
		encoded = append(encoded, byte(value&0x7f)|0x80)
		value >>= 7
	}
	return append(encoded, byte(value))
}

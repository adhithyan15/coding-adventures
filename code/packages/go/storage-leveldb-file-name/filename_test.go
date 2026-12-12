package storageleveldbfilename

import (
	"math"
	"strings"
	"testing"
)

func TestParseAllLevelDBBasenameKindsAndVariants(t *testing.T) {
	for _, test := range []struct {
		name string
		want File
	}{
		{"000123.log", File{Kind: Log, Number: 123}},
		{"0.log", File{Kind: Log}},
		{"000007.ldb", File{Kind: Table, Number: 7}},
		{"7.sst", File{Kind: Table, Number: 7, Variant: LegacyTable}},
		{"MANIFEST-000042", File{Kind: Descriptor, Number: 42}},
		{"MANIFEST-0", File{Kind: Descriptor}},
		{"000005.dbtmp", File{Kind: Temp, Number: 5}},
		{"CURRENT", File{Kind: Current}},
		{"LOCK", File{Kind: Lock}},
		{"LOG", File{Kind: InfoLog}},
		{"LOG.old", File{Kind: InfoLog, Variant: OldInfoLog}},
		{strings.Repeat("0", 4000) + "9.log", File{Kind: Log, Number: 9}},
		{"18446744073709551615.log", File{Kind: Log, Number: math.MaxUint64}},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Parse(test.name)
			if err != nil || got != test.want {
				t.Fatalf("Parse(%q) = %#v, %v; want %#v", test.name, got, err, test.want)
			}
		})
	}
}

func TestParseRejectsNonExactOrInvalidNames(t *testing.T) {
	invalid := []string{
		"", "0", ".log", "CURRENT/", "dir/CURRENT", `dir\CURRENT`,
		"+1.log", "-1.log", " 1.log", "1 .log", "１２.log", "١.log",
		"18446744073709551616.log", "999999999999999999999999999999.log",
		"MANIFEST-", "MANIFEST-+1", "MANIFEST-1x", "MANIFEST-1.log",
		"1.log.old", "1.LOG", "1.sst.tmp", "1.ldb.old", "1.dbtmpx", "1..log",
		"LOG.old.extra", "CURRENT.old", "MANIFEST-1/CURRENT",
	}
	for _, name := range invalid {
		t.Run(name, func(t *testing.T) {
			file, err := Parse(name)
			if err != ErrInvalidName || file != (File{}) {
				t.Fatalf("Parse(%q) = %#v, %v; want zero and exact ErrInvalidName", name, file, err)
			}
		})
	}
}

func TestFormatCanonicalPaddingAndLegacyVariants(t *testing.T) {
	for _, test := range []struct {
		file File
		want string
	}{
		{File{Kind: Log, Number: 1}, "000001.log"},
		{File{Kind: Table, Number: 42}, "000042.ldb"},
		{File{Kind: Table, Number: 42, Variant: LegacyTable}, "000042.sst"},
		{File{Kind: Descriptor, Number: 1}, "MANIFEST-000001"},
		{File{Kind: Temp, Number: 1234567}, "1234567.dbtmp"},
		{File{Kind: Log, Number: math.MaxUint64}, "18446744073709551615.log"},
		{File{Kind: Current}, "CURRENT"},
		{File{Kind: Lock}, "LOCK"},
		{File{Kind: InfoLog}, "LOG"},
		{File{Kind: InfoLog, Variant: OldInfoLog}, "LOG.old"},
	} {
		got, err := Format(test.file)
		if err != nil || got != test.want {
			t.Fatalf("Format(%#v) = %q, %v; want %q", test.file, got, err, test.want)
		}
		parsed, err := Parse(got)
		if err != nil || parsed != test.file {
			t.Fatalf("Parse(Format(%#v)) = %#v, %v", test.file, parsed, err)
		}
	}
}

func TestFormatRefusalsReturnEmptyStringAndStableErrors(t *testing.T) {
	for _, test := range []struct {
		name string
		file File
		want error
	}{
		{"unknown kind", File{Kind: Kind(255)}, ErrInvalidKind},
		{"zero log", File{Kind: Log}, ErrInvalidNumber},
		{"zero table", File{Kind: Table}, ErrInvalidNumber},
		{"nonzero current", File{Kind: Current, Number: 1}, ErrInvalidNumber},
		{"table wrong variant", File{Kind: Table, Number: 1, Variant: OldInfoLog}, ErrInvalidVariant},
		{"log wrong variant", File{Kind: Log, Number: 1, Variant: LegacyTable}, ErrInvalidVariant},
		{"info wrong variant", File{Kind: InfoLog, Variant: LegacyTable}, ErrInvalidVariant},
		{"unknown variant", File{Kind: Current, Variant: Variant(255)}, ErrInvalidVariant},
		{"descriptor zero", File{Kind: Descriptor}, ErrInvalidNumber},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Format(test.file)
			if err != test.want || got != "" {
				t.Fatalf("Format(%#v) = %q, %v; want empty and exact %v", test.file, got, err, test.want)
			}
		})
	}
}

func FuzzParse(f *testing.F) {
	for _, seed := range []string{
		"CURRENT", "000001.log", "0.sst", "MANIFEST-18446744073709551615",
		"LOG.old", "1..log", "18446744073709551616.log", "１２.log",
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, name string) {
		file, err := Parse(name)
		if err != nil {
			if err != ErrInvalidName || file != (File{}) {
				t.Fatalf("invalid Parse result = %#v, %v", file, err)
			}
			return
		}
		if file.Number == 0 && (file.Kind == Log || file.Kind == Table || file.Kind == Descriptor || file.Kind == Temp) {
			if _, err := Format(file); err != ErrInvalidNumber {
				t.Fatalf("zero numbered parse should remain unformattable: %#v, %v", file, err)
			}
			return
		}
		canonical, err := Format(file)
		if err != nil {
			t.Fatalf("parsed file cannot format: %#v, %v", file, err)
		}
		reparsed, err := Parse(canonical)
		if err != nil || reparsed != file {
			t.Fatalf("canonical roundtrip = %#v, %v", reparsed, err)
		}
	})
}

func FuzzFormat(f *testing.F) {
	f.Add(uint8(Log), uint64(1), uint8(Default))
	f.Add(uint8(Table), uint64(math.MaxUint64), uint8(LegacyTable))
	f.Add(uint8(Current), uint64(0), uint8(Default))
	f.Fuzz(func(t *testing.T, kind uint8, number uint64, variant uint8) {
		file := File{Kind: Kind(kind), Number: number, Variant: Variant(variant)}
		name, err := Format(file)
		if err != nil {
			if name != "" || (err != ErrInvalidKind && err != ErrInvalidVariant && err != ErrInvalidNumber) {
				t.Fatalf("format refusal = %q, %v", name, err)
			}
			return
		}
		parsed, err := Parse(name)
		if err != nil || parsed != file {
			t.Fatalf("Format roundtrip = %#v, %v for %#v", parsed, err, file)
		}
	})
}

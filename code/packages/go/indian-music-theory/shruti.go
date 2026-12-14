package indianmusictheory

import (
	"fmt"
	"math"
	"math/bits"
)

// 22-Shruti Exact-Rational Tuning & Just Intonation (IND01).
//
// Indian classical music divides the octave (Saptak) into 22 microtonal
// intervals called Shrutis rather than 12 equal-tempered semitones. Each Shruti
// is an exact just-intonation frequency ratio p/q relative to the tonic Shadja (Sa):
//
//   Index:  0    1       2      3     4    5      6    7    8     9    10
//   Ratio: 1/1 256/243 16/15  10/9  9/8  32/27  6/5  5/4  81/64 4/3  27/20
//   Swara: Sa   r1      r2     R1    R2   g1     g2   G1   G2    M1   M2
//
//   Index:  11     12      13   14      15   16   17     18    19   20    21
//   Ratio: 45/32 729/512  3/2 128/81  8/5  5/3  27/16  16/9  9/5  15/8 243/128
//   Swara:  m1     m2      Pa   d1     d2   D1   D2     n1    n2   N1    N2
//
// All rational arithmetic uses checked 64/128-bit integer operations (CWE-190)
// and iterative Euclidean GCD reduction (CWE-674), never floating-point
// approximations for interval ratios.

// Canonical Shruti, tonic frequency, and octave-shift bounds.
const (
	ShrutiCount    = 22
	MinSaHz        = 20.0
	MaxSaHz        = 2000.0
	DefaultSaHz    = 261.6255653005986
	MinOctaveShift = -8
	MaxOctaveShift = 8
)

// Uint128 represents an unsigned 128-bit integer (Hi * 2^64 + Lo) for exact
// cross-term rational reduction without overflow.
type Uint128 struct {
	Hi uint64
	Lo uint64
}

func u128From64(v uint64) Uint128 {
	return Uint128{Lo: v}
}

func (a Uint128) isZero() bool {
	return a.Hi == 0 && a.Lo == 0
}

func (a Uint128) cmp(b Uint128) int {
	if a.Hi < b.Hi {
		return -1
	}
	if a.Hi > b.Hi {
		return 1
	}
	if a.Lo < b.Lo {
		return -1
	}
	if a.Lo > b.Lo {
		return 1
	}
	return 0
}

func (a Uint128) sub(b Uint128) Uint128 {
	lo, borrow := bits.Sub64(a.Lo, b.Lo, 0)
	hi, _ := bits.Sub64(a.Hi, b.Hi, borrow)
	return Uint128{Hi: hi, Lo: lo}
}

func (a Uint128) checkedMul2() (Uint128, bool) {
	if (a.Hi >> 63) != 0 {
		return Uint128{}, false
	}
	return Uint128{
		Hi: (a.Hi << 1) | (a.Lo >> 63),
		Lo: a.Lo << 1,
	}, true
}

func (a Uint128) mul64(b uint64) (Uint128, bool) {
	hi1, lo := bits.Mul64(a.Lo, b)
	hi2, lo2 := bits.Mul64(a.Hi, b)
	if hi2 != 0 {
		return Uint128{}, false
	}
	hi, carry := bits.Add64(hi1, lo2, 0)
	if carry != 0 {
		return Uint128{}, false
	}
	return Uint128{Hi: hi, Lo: lo}, true
}

func mulU64To128(a, b uint64) Uint128 {
	hi, lo := bits.Mul64(a, b)
	return Uint128{Hi: hi, Lo: lo}
}

// divModU128 performs strictly iterative 128-bit unsigned integer division
// (zero recursion, fixed 128 iterations, CWE-674 / CWE-835).
func divModU128(a, b Uint128) (Uint128, Uint128) {
	if b.isZero() {
		return Uint128{}, Uint128{}
	}
	if a.Hi == 0 && b.Hi == 0 {
		return u128From64(a.Lo / b.Lo), u128From64(a.Lo % b.Lo)
	}
	if a.cmp(b) < 0 {
		return Uint128{}, a
	}
	var q, r Uint128
	for i := 127; i >= 0; i-- {
		r = Uint128{Hi: (r.Hi << 1) | (r.Lo >> 63), Lo: r.Lo << 1}
		if i >= 64 {
			r.Lo |= (a.Hi >> uint(i-64)) & 1
		} else {
			r.Lo |= (a.Lo >> uint(i)) & 1
		}
		if r.cmp(b) >= 0 {
			r = r.sub(b)
			if i >= 64 {
				q.Hi |= uint64(1) << uint(i-64)
			} else {
				q.Lo |= uint64(1) << uint(i)
			}
		}
	}
	return q, r
}

// GcdU64 computes the greatest common divisor of two uint64 values iteratively (CWE-674).
func GcdU64(a, b uint64) uint64 {
	for b != 0 {
		a, b = b, a%b
	}
	return a
}

// GcdU128 computes the greatest common divisor of two Uint128 values iteratively (CWE-674).
func GcdU128(a, b Uint128) Uint128 {
	for !b.isZero() {
		_, rem := divModU128(a, b)
		a, b = b, rem
	}
	return a
}

// ValidateSaHz checks that tonic Sa frequency is finite and within [MinSaHz, MaxSaHz].
func ValidateSaHz(saHz float64) (float64, error) {
	if !isFinite(saHz) || saHz < MinSaHz || saHz > MaxSaHz {
		return 0, NewInvalidInputError(fmt.Sprintf("sa_hz must be finite and within [%g, %g], got %g", MinSaHz, MaxSaHz, saHz))
	}
	return saHz, nil
}

// RationalRatio is an exact, irreducible positive rational pitch ratio Num / Den.
// Invariants when constructed via NewRationalRatio: Num >= 1, Den >= 1, GcdU64(Num, Den) == 1.
type RationalRatio struct {
	Num uint64
	Den uint64
}

func (r RationalRatio) ensurePositive() error {
	if r.Num == 0 || r.Den == 0 {
		return NewInvalidInputError("rational pitch ratio numerator and denominator must both be > 0")
	}
	return nil
}

// NewRationalRatio constructs a reduced positive rational ratio Num / Den.
// Rejects zero numerator or zero denominator (CWE-20 / CWE-369).
func NewRationalRatio(num, den uint64) (RationalRatio, error) {
	if num == 0 || den == 0 {
		return RationalRatio{}, NewInvalidInputError("rational pitch ratio numerator and denominator must both be > 0")
	}
	g := GcdU64(num, den)
	return RationalRatio{
		Num: num / g,
		Den: den / g,
	}, nil
}

// CheckedMul multiplies two ratios with cross-term GCD reduction and 128-bit overflow checks (CWE-190).
func (r RationalRatio) CheckedMul(other RationalRatio) (RationalRatio, error) {
	if err := r.ensurePositive(); err != nil {
		return RationalRatio{}, err
	}
	if err := other.ensurePositive(); err != nil {
		return RationalRatio{}, err
	}
	g1 := GcdU64(r.Num, other.Den)
	g2 := GcdU64(other.Num, r.Den)
	a := r.Num / g1
	b := other.Num / g2
	c := r.Den / g2
	d := other.Den / g1

	numWide := mulU64To128(a, b)
	denWide := mulU64To128(c, d)
	g := GcdU128(numWide, denWide)
	numRed, _ := divModU128(numWide, g)
	denRed, _ := divModU128(denWide, g)
	if numRed.Hi != 0 {
		return RationalRatio{}, NewOverflowError("rational multiplication numerator exceeds uint64")
	}
	if denRed.Hi != 0 {
		return RationalRatio{}, NewOverflowError("rational multiplication denominator exceeds uint64")
	}
	return RationalRatio{Num: numRed.Lo, Den: denRed.Lo}, nil
}

// Recip returns the reciprocal Den / Num.
func (r RationalRatio) Recip() RationalRatio {
	return RationalRatio{Num: r.Den, Den: r.Num}
}

// CheckedDiv divides r by other using exact checked rational multiplication.
func (r RationalRatio) CheckedDiv(other RationalRatio) (RationalRatio, error) {
	if err := r.ensurePositive(); err != nil {
		return RationalRatio{}, err
	}
	if err := other.ensurePositive(); err != nil {
		return RationalRatio{}, err
	}
	return r.CheckedMul(other.Recip())
}

// NormalizeToOctave folds any positive rational ratio by powers of 2 into [1/1, 2/1).
func (r RationalRatio) NormalizeToOctave() (RationalRatio, error) {
	if err := r.ensurePositive(); err != nil {
		return RationalRatio{}, err
	}
	num := u128From64(r.Num)
	den := u128From64(r.Den)

	for num.cmp(den) < 0 {
		next, ok := num.checkedMul2()
		if !ok {
			return RationalRatio{}, NewOverflowError("octave fold numerator overflow")
		}
		num = next
	}
	for {
		den2, ok := den.checkedMul2()
		if !ok || num.cmp(den2) < 0 {
			break
		}
		den = den2
	}

	g := GcdU128(num, den)
	numRed, _ := divModU128(num, g)
	denRed, _ := divModU128(den, g)
	if numRed.Hi != 0 {
		return RationalRatio{}, NewOverflowError("normalized numerator exceeds uint64")
	}
	if denRed.Hi != 0 {
		return RationalRatio{}, NewOverflowError("normalized denominator exceeds uint64")
	}
	return RationalRatio{Num: numRed.Lo, Den: denRed.Lo}, nil
}

// ToFloat64 converts this exact rational ratio to float64 (returns NaN if Num == 0 || Den == 0).
func (r RationalRatio) ToFloat64() float64 {
	if r.Num == 0 || r.Den == 0 {
		return math.NaN()
	}
	return float64(r.Num) / float64(r.Den)
}

// ToCents converts this ratio to cents relative to 1/1 (1200 * log2(Num/Den)).
// Returns NaN if Num == 0 || Den == 0.
func (r RationalRatio) ToCents() float64 {
	if r.Num == 0 || r.Den == 0 {
		return math.NaN()
	}
	return 1200.0 * math.Log2(r.ToFloat64())
}

// ToFrequencyHz computes frequency in Hertz for a given tonic saHz and octaveShift in [-8, 8].
func (r RationalRatio) ToFrequencyHz(saHz float64, octaveShift int) (float64, error) {
	if err := r.ensurePositive(); err != nil {
		return 0, err
	}
	sa, err := ValidateSaHz(saHz)
	if err != nil {
		return 0, err
	}
	if octaveShift < MinOctaveShift || octaveShift > MaxOctaveShift {
		return 0, NewInvalidInputError(fmt.Sprintf("octave_shift must be within [%d, %d], got %d", MinOctaveShift, MaxOctaveShift, octaveShift))
	}
	hz := sa * r.ToFloat64() * math.Pow(2.0, float64(octaveShift))
	if !isFinite(hz) || hz < 1.0e-30 {
		return 0, NewOverflowError("computed frequency is non-finite or underflowed")
	}
	return hz, nil
}

// Cmp provides a total ordering on RationalRatio consistent with == even for unreduced literals.
func (r RationalRatio) Cmp(other RationalRatio) int {
	lhs := mulU64To128(r.Num, other.Den)
	rhs := mulU64To128(other.Num, r.Den)
	if c := lhs.cmp(rhs); c != 0 {
		return c
	}
	if r.Num < other.Num {
		return -1
	}
	if r.Num > other.Num {
		return 1
	}
	if r.Den < other.Den {
		return -1
	}
	if r.Den > other.Den {
		return 1
	}
	return 0
}

// String formats RationalRatio as "Num/Den".
func (r RationalRatio) String() string {
	return fmt.Sprintf("%d/%d", r.Num, r.Den)
}

// ShrutiInfo holds metadata for one of the 22 canonical Shrutis.
type ShrutiInfo struct {
	Index       uint8
	Name        string
	SwaraSymbol string
	Ratio       RationalRatio
}

var shrutiTableData = [ShrutiCount]ShrutiInfo{
	{Index: 0, Name: "Shadja (Sa)", SwaraSymbol: "S", Ratio: RationalRatio{1, 1}},
	{Index: 1, Name: "Ekashruti Rishabh", SwaraSymbol: "r1", Ratio: RationalRatio{256, 243}},
	{Index: 2, Name: "Dvishruti Rishabh", SwaraSymbol: "r2", Ratio: RationalRatio{16, 15}},
	{Index: 3, Name: "Trishruti Rishabh", SwaraSymbol: "R1", Ratio: RationalRatio{10, 9}},
	{Index: 4, Name: "Chatushruti Rishabh", SwaraSymbol: "R2", Ratio: RationalRatio{9, 8}},
	{Index: 5, Name: "Ekashruti Gandhar", SwaraSymbol: "g1", Ratio: RationalRatio{32, 27}},
	{Index: 6, Name: "Sadharana Gandhar", SwaraSymbol: "g2", Ratio: RationalRatio{6, 5}},
	{Index: 7, Name: "Antara Gandhar", SwaraSymbol: "G1", Ratio: RationalRatio{5, 4}},
	{Index: 8, Name: "Chyuta Madhyama Gandhar", SwaraSymbol: "G2", Ratio: RationalRatio{81, 64}},
	{Index: 9, Name: "Shuddha Madhyama", SwaraSymbol: "M1", Ratio: RationalRatio{4, 3}},
	{Index: 10, Name: "Ekashruti Madhyama", SwaraSymbol: "M2", Ratio: RationalRatio{27, 20}},
	{Index: 11, Name: "Prati Madhyama", SwaraSymbol: "m1", Ratio: RationalRatio{45, 32}},
	{Index: 12, Name: "Tivra Madhyama", SwaraSymbol: "m2", Ratio: RationalRatio{729, 512}},
	{Index: 13, Name: "Panchama (Pa)", SwaraSymbol: "P", Ratio: RationalRatio{3, 2}},
	{Index: 14, Name: "Ekashruti Dhaivat", SwaraSymbol: "d1", Ratio: RationalRatio{128, 81}},
	{Index: 15, Name: "Dvishruti Dhaivat", SwaraSymbol: "d2", Ratio: RationalRatio{8, 5}},
	{Index: 16, Name: "Trishruti Dhaivat", SwaraSymbol: "D1", Ratio: RationalRatio{5, 3}},
	{Index: 17, Name: "Chatushruti Dhaivat", SwaraSymbol: "D2", Ratio: RationalRatio{27, 16}},
	{Index: 18, Name: "Kaishiki Nishad", SwaraSymbol: "n1", Ratio: RationalRatio{16, 9}},
	{Index: 19, Name: "Komal Nishad", SwaraSymbol: "n2", Ratio: RationalRatio{9, 5}},
	{Index: 20, Name: "Kakali Nishad", SwaraSymbol: "N1", Ratio: RationalRatio{15, 8}},
	{Index: 21, Name: "Chyuta Shadja Nishad", SwaraSymbol: "N2", Ratio: RationalRatio{243, 128}},
}

// ShrutiTable returns an immutable value copy of the canonical 22-Shruti just-intonation table.
func ShrutiTable() [ShrutiCount]ShrutiInfo {
	return shrutiTableData
}

// ShrutiRatio looks up the exact rational ratio for Shruti index in 0..22 (Warrant-bound).
func ShrutiRatio(index uint8) (RationalRatio, error) {
	if int(index) >= ShrutiCount {
		return RationalRatio{}, NewInvalidInputError(fmt.Sprintf("shruti index must be in 0..%d, got %d", ShrutiCount, index))
	}
	return shrutiTableData[index].Ratio, nil
}

// ShrutiInfoByIndex looks up full metadata for Shruti index in 0..22.
func ShrutiInfoByIndex(index uint8) (ShrutiInfo, error) {
	if int(index) >= ShrutiCount {
		return ShrutiInfo{}, NewInvalidInputError(fmt.Sprintf("shruti index must be in 0..%d, got %d", ShrutiCount, index))
	}
	return shrutiTableData[index], nil
}

// ShrutiFrequencyHz computes the frequency in Hertz of Shruti index relative to saHz and octaveShift.
func ShrutiFrequencyHz(index uint8, saHz float64, octaveShift int) (float64, error) {
	ratio, err := ShrutiRatio(index)
	if err != nil {
		return 0, err
	}
	return ratio.ToFrequencyHz(saHz, octaveShift)
}

package indianmusictheory

import (
	"fmt"
	"math"
	"strings"
)

// Hindustani Thaats, Carnatic 72-Melakarta System & Canonical Ragas (IND01).
//
// Covers both northern (Hindustani) and southern (Carnatic) modal frameworks:
//   1. 10 Hindustani Thaats (Bhatkhande classification)
//   2. 72 Carnatic Melakartas across 12 Chakras respecting R <= G and D <= N
//   3. 17 canonical Hindustani and Carnatic Ragas with Aroha, Avaroha, Vadi,
//      Samvadi, Pakad, and per-swara 22-Shruti microtonal indices

const (
	ThaatCount           = 10
	MelakartaCount uint8 = 72
	ChakraCount          = 12
)

// Tradition distinguishes Hindustani and Carnatic classical music traditions.
type Tradition uint8

const (
	TraditionHindustani Tradition = iota
	TraditionCarnatic
)

// Swara enumerates the twelve Hindustani Swara pitch categories.
type Swara uint8

const (
	SwaraSa Swara = iota
	SwaraKomalRe
	SwaraShuddhaRe
	SwaraKomalGa
	SwaraShuddhaGa
	SwaraShuddhaMa
	SwaraTivraMa
	SwaraPa
	SwaraKomalDha
	SwaraShuddhaDha
	SwaraKomalNi
	SwaraShuddhaNi
)

// Symbol returns the canonical Bhatkhande notation symbol for this Swara.
func (s Swara) Symbol() string {
	switch s {
	case SwaraSa:
		return "S"
	case SwaraKomalRe:
		return "r"
	case SwaraShuddhaRe:
		return "R"
	case SwaraKomalGa:
		return "g"
	case SwaraShuddhaGa:
		return "G"
	case SwaraShuddhaMa:
		return "M"
	case SwaraTivraMa:
		return "M'"
	case SwaraPa:
		return "P"
	case SwaraKomalDha:
		return "d"
	case SwaraShuddhaDha:
		return "D"
	case SwaraKomalNi:
		return "n"
	case SwaraShuddhaNi:
		return "N"
	default:
		return "?"
	}
}

// DefaultShrutiIndex returns the default 22-Shruti index (0..22) for this Swara.
func (s Swara) DefaultShrutiIndex() uint8 {
	switch s {
	case SwaraSa:
		return 0
	case SwaraKomalRe:
		return 2
	case SwaraShuddhaRe:
		return 4
	case SwaraKomalGa:
		return 6
	case SwaraShuddhaGa:
		return 7
	case SwaraShuddhaMa:
		return 9
	case SwaraTivraMa:
		return 11
	case SwaraPa:
		return 13
	case SwaraKomalDha:
		return 15
	case SwaraShuddhaDha:
		return 16
	case SwaraKomalNi:
		return 18
	case SwaraShuddhaNi:
		return 20
	default:
		return 0
	}
}

// Thaat enumerates the 10 canonical Hindustani parent scales.
type Thaat uint8

const (
	ThaatBilawal Thaat = iota
	ThaatKalyan
	ThaatKhamaj
	ThaatBhairav
	ThaatPoorvi
	ThaatMarwa
	ThaatKafi
	ThaatAsavari
	ThaatBhairavi
	ThaatTodi
)

// ThaatInfo holds metadata and the 7-swara scale definition for a Hindustani Thaat.
type ThaatInfo struct {
	Thaat         Thaat
	Name          string
	Swaras        [7]Swara
	ShrutiIndices [7]uint8
}

var thaatTableData = [ThaatCount]ThaatInfo{
	{
		Thaat:         ThaatBilawal,
		Name:          "Bilawal",
		Swaras:        [7]Swara{SwaraSa, SwaraShuddhaRe, SwaraShuddhaGa, SwaraShuddhaMa, SwaraPa, SwaraShuddhaDha, SwaraShuddhaNi},
		ShrutiIndices: [7]uint8{0, 4, 7, 9, 13, 16, 20},
	},
	{
		Thaat:         ThaatKalyan,
		Name:          "Kalyan",
		Swaras:        [7]Swara{SwaraSa, SwaraShuddhaRe, SwaraShuddhaGa, SwaraTivraMa, SwaraPa, SwaraShuddhaDha, SwaraShuddhaNi},
		ShrutiIndices: [7]uint8{0, 4, 7, 11, 13, 16, 20},
	},
	{
		Thaat:         ThaatKhamaj,
		Name:          "Khamaj",
		Swaras:        [7]Swara{SwaraSa, SwaraShuddhaRe, SwaraShuddhaGa, SwaraShuddhaMa, SwaraPa, SwaraShuddhaDha, SwaraKomalNi},
		ShrutiIndices: [7]uint8{0, 4, 7, 9, 13, 16, 18},
	},
	{
		Thaat:         ThaatBhairav,
		Name:          "Bhairav",
		Swaras:        [7]Swara{SwaraSa, SwaraKomalRe, SwaraShuddhaGa, SwaraShuddhaMa, SwaraPa, SwaraKomalDha, SwaraShuddhaNi},
		ShrutiIndices: [7]uint8{0, 1, 7, 9, 13, 14, 20},
	},
	{
		Thaat:         ThaatPoorvi,
		Name:          "Poorvi",
		Swaras:        [7]Swara{SwaraSa, SwaraKomalRe, SwaraShuddhaGa, SwaraTivraMa, SwaraPa, SwaraKomalDha, SwaraShuddhaNi},
		ShrutiIndices: [7]uint8{0, 2, 7, 11, 13, 15, 20},
	},
	{
		Thaat:         ThaatMarwa,
		Name:          "Marwa",
		Swaras:        [7]Swara{SwaraSa, SwaraKomalRe, SwaraShuddhaGa, SwaraTivraMa, SwaraPa, SwaraShuddhaDha, SwaraShuddhaNi},
		ShrutiIndices: [7]uint8{0, 2, 7, 11, 13, 16, 20},
	},
	{
		Thaat:         ThaatKafi,
		Name:          "Kafi",
		Swaras:        [7]Swara{SwaraSa, SwaraShuddhaRe, SwaraKomalGa, SwaraShuddhaMa, SwaraPa, SwaraShuddhaDha, SwaraKomalNi},
		ShrutiIndices: [7]uint8{0, 3, 6, 9, 13, 16, 18},
	},
	{
		Thaat:         ThaatAsavari,
		Name:          "Asavari",
		Swaras:        [7]Swara{SwaraSa, SwaraShuddhaRe, SwaraKomalGa, SwaraShuddhaMa, SwaraPa, SwaraKomalDha, SwaraKomalNi},
		ShrutiIndices: [7]uint8{0, 4, 5, 9, 13, 14, 18},
	},
	{
		Thaat:         ThaatBhairavi,
		Name:          "Bhairavi",
		Swaras:        [7]Swara{SwaraSa, SwaraKomalRe, SwaraKomalGa, SwaraShuddhaMa, SwaraPa, SwaraKomalDha, SwaraKomalNi},
		ShrutiIndices: [7]uint8{0, 2, 5, 9, 13, 15, 18},
	},
	{
		Thaat:         ThaatTodi,
		Name:          "Todi",
		Swaras:        [7]Swara{SwaraSa, SwaraKomalRe, SwaraKomalGa, SwaraTivraMa, SwaraPa, SwaraKomalDha, SwaraShuddhaNi},
		ShrutiIndices: [7]uint8{0, 1, 5, 12, 13, 14, 20},
	},
}

// ThaatTable returns a value copy of all 10 canonical Hindustani Thaats.
func ThaatTable() [ThaatCount]ThaatInfo {
	return thaatTableData
}

// GetThaatInfo looks up a Hindustani Thaat definition.
func GetThaatInfo(thaat Thaat) ThaatInfo {
	if int(thaat) < ThaatCount {
		return thaatTableData[thaat]
	}
	return thaatTableData[0]
}

var chakraNamesData = [ChakraCount]string{
	"Indu", "Netra", "Agni", "Veda", "Bana", "Rutu",
	"Rishi", "Vasu", "Brahma", "Disi", "Rudra", "Aditya",
}

// ChakraNames returns the 12 Carnatic Melakarta Chakra names.
func ChakraNames() [ChakraCount]string {
	return chakraNamesData
}

var melakartaNamesData = [MelakartaCount]string{
	// Suddha Madhyama (1..=36)
	"Kanakangi", "Ratnangi", "Ganamurti", "Vanaspati", "Manavati", "Tanarupi",
	"Senavati", "Hanumatodi", "Dhenuka", "Natakapriya", "Kokilapriya", "Rupavati",
	"Gayakapriya", "Vakulabharanam", "Mayamalavagowla", "Chakravakam", "Suryakantam", "Hatakambari",
	"Jhankaradhwani", "Natabhairavi", "Keeravani", "Kharaharapriya", "Gourimanohari", "Varunapriya",
	"Mararanjani", "Charukesi", "Sarasangi", "Harikambhoji", "Dheerasankarabharanam", "Naganandini",
	"Yagapriya", "Ragavardhani", "Gangeyabhushani", "Vagadheeswari", "Shulini", "Chalanata",
	// Prati Madhyama (37..=72)
	"Salagam", "Jalarnavam", "Jhalavarali", "Navaneetam", "Pavani", "Raghupriya",
	"Gavambhodi", "Bhavapriya", "Shubhapantuvarali", "Shadvidamargini", "Suvarnangi", "Divyamani",
	"Dhavalambari", "Namanarayani", "Kamavardhani", "Ramapriya", "Gamanashrama", "Vishwambari",
	"Shamalangi", "Shanmukhapriya", "Simhendramadhyamam", "Hemavati", "Dharmavati", "Neetimati",
	"Kantamani", "Rishabhapriya", "Latangi", "Vachaspati", "Mechakalyani", "Chitrambari",
	"Sucharitra", "Jyotiswarupini", "Dhatuvardhani", "Nasikabhushani", "Kosalam", "Rasikapriya",
}

// MelakartaNames returns the 72 canonical Carnatic Melakarta names (number-1 indexed).
func MelakartaNames() [MelakartaCount]string {
	return melakartaNamesData
}

// MelakartaSwaras holds the swara variant indices (R, G, M, D, N) of a Carnatic Melakarta (Warrant-bound).
type MelakartaSwaras struct {
	R uint8
	G uint8
	M uint8
	D uint8
	N uint8
}

// ToShrutiIndices maps (S, R, G, M, P, D, N) to 22-Shruti indices.
func (m MelakartaSwaras) ToShrutiIndices() [7]uint8 {
	var rIdx uint8 = 6
	switch m.R {
	case 1:
		rIdx = 2
	case 2:
		rIdx = 4
	}
	var gIdx uint8 = 7
	switch m.G {
	case 1:
		gIdx = 4
	case 2:
		gIdx = 6
	}
	var mIdx uint8 = 11
	if m.M == 1 {
		mIdx = 9
	}
	var dIdx uint8 = 18
	switch m.D {
	case 1:
		dIdx = 15
	case 2:
		dIdx = 16
	}
	var nIdx uint8 = 20
	switch m.N {
	case 1:
		nIdx = 16
	case 2:
		nIdx = 18
	}
	return [7]uint8{0, rIdx, gIdx, mIdx, 13, dIdx, nIdx}
}

// MelakartaInfo holds full metadata for one of the 72 Carnatic Melakarta ragas.
type MelakartaInfo struct {
	Number        uint8
	Name          string
	ChakraIndex   uint8
	ChakraName    string
	Swaras        MelakartaSwaras
	ShrutiIndices [7]uint8
}

// GetMelakartaSwaras algorithmically computes the swaras of Carnatic Melakarta
// number in 1..=72 (Warrant-bound).
func GetMelakartaSwaras(number uint8) (MelakartaSwaras, error) {
	if number == 0 || number > MelakartaCount {
		return MelakartaSwaras{}, NewInvalidInputError(fmt.Sprintf("melakarta number must be in 1..=%d, got %d", MelakartaCount, number))
	}
	z := number - 1
	var m uint8 = 2
	if number <= 36 {
		m = 1
	}
	p := (z % 36) / 6
	u := z % 6

	var r, g uint8
	switch p {
	case 0:
		r, g = 1, 1
	case 1:
		r, g = 1, 2
	case 2:
		r, g = 1, 3
	case 3:
		r, g = 2, 2
	case 4:
		r, g = 2, 3
	default:
		r, g = 3, 3
	}

	var d, n uint8
	switch u {
	case 0:
		d, n = 1, 1
	case 1:
		d, n = 1, 2
	case 2:
		d, n = 1, 3
	case 3:
		d, n = 2, 2
	case 4:
		d, n = 2, 3
	default:
		d, n = 3, 3
	}

	return MelakartaSwaras{R: r, G: g, M: m, D: d, N: n}, nil
}

// GetMelakartaInfo looks up full metadata for Carnatic Melakarta number in 1..=72.
func GetMelakartaInfo(number uint8) (MelakartaInfo, error) {
	swaras, err := GetMelakartaSwaras(number)
	if err != nil {
		return MelakartaInfo{}, err
	}
	idx := int(number - 1)
	chakraZero := idx / 6
	return MelakartaInfo{
		Number:        number,
		Name:          melakartaNamesData[idx],
		ChakraIndex:   uint8(chakraZero + 1),
		ChakraName:    chakraNamesData[chakraZero],
		Swaras:        swaras,
		ShrutiIndices: swaras.ToShrutiIndices(),
	}, nil
}

// SwaraStep is one step in a raga's Aroha, Avaroha, or Pakad with exact Shruti assignment.
type SwaraStep struct {
	Swara        Swara
	ShrutiIndex  uint8
	OctaveOffset int8
}

// Ratio resolves the exact rational ratio (in [1/1, 2/1)) for this step's Shruti.
func (s SwaraStep) Ratio() (RationalRatio, error) {
	return ShrutiRatio(s.ShrutiIndex)
}

// FrequencyHz resolves the frequency in Hertz relative to saHz.
func (s SwaraStep) FrequencyHz(saHz float64, baseOctave int) (float64, error) {
	off := int(s.OctaveOffset)
	if (off > 0 && baseOctave > math.MaxInt-off) || (off < 0 && baseOctave < math.MinInt-off) {
		return 0, NewOverflowError("octave offset overflow")
	}
	return ShrutiFrequencyHz(s.ShrutiIndex, saHz, baseOctave+off)
}

// RagaId identifies one of the 17 canonical Hindustani and Carnatic ragas.
type RagaId uint8

const (
	RagaYaman RagaId = iota
	RagaBhairav
	RagaBhairavi
	RagaBhimpalasi
	RagaDarbariKanada
	RagaMalkauns
	RagaBageshri
	RagaKhamaj
	RagaTodi
	RagaKalyani
	RagaShankarabharanam
	RagaKharaharapriya
	RagaMayamalavagowla
	RagaMohanam
	RagaHamsadhwani
	RagaDesh
	RagaBhoopali
)

// Raga is a canonical Raga definition including Aroha, Avaroha, Vadi, Samvadi, and Pakad.
type Raga struct {
	ID        RagaId
	Name      string
	Tradition Tradition
	Thaat     *Thaat
	Melakarta *uint8
	Aroha     []SwaraStep
	Avaroha   []SwaraStep
	Vadi      Swara
	Samvadi   Swara
	Pakad     []SwaraStep
	Praahara  string
}

func stepsFrequenciesHz(steps []SwaraStep, saHz float64) ([]float64, error) {
	freqs := make([]float64, 0, len(steps))
	for _, step := range steps {
		hz, err := step.FrequencyHz(saHz, 0)
		if err != nil {
			return nil, err
		}
		freqs = append(freqs, hz)
	}
	return freqs, nil
}

// ArohaFrequenciesHz computes frequencies in Hertz for every step of the Aroha relative to saHz.
func (r Raga) ArohaFrequenciesHz(saHz float64) ([]float64, error) {
	return stepsFrequenciesHz(r.Aroha, saHz)
}

// AvarohaFrequenciesHz computes frequencies in Hertz for every step of the Avaroha relative to saHz.
func (r Raga) AvarohaFrequenciesHz(saHz float64) ([]float64, error) {
	return stepsFrequenciesHz(r.Avaroha, saHz)
}

func thaatPtr(t Thaat) *Thaat { return &t }
func u8Ptr(v uint8) *uint8    { return &v }

var (
	yamanAroha = []SwaraStep{
		{SwaraShuddhaNi, 20, -1}, {SwaraShuddhaRe, 4, 0}, {SwaraShuddhaGa, 7, 0},
		{SwaraTivraMa, 11, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraShuddhaNi, 20, 0}, {SwaraSa, 0, 1},
	}
	yamanAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraShuddhaNi, 20, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraPa, 13, 0},
		{SwaraTivraMa, 11, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraSa, 0, 0},
	}
	yamanPakad = []SwaraStep{
		{SwaraShuddhaNi, 20, -1}, {SwaraShuddhaRe, 4, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraShuddhaRe, 4, 0},
		{SwaraSa, 0, 0}, {SwaraPa, 13, 0}, {SwaraTivraMa, 11, 0}, {SwaraShuddhaGa, 7, 0},
		{SwaraShuddhaRe, 4, 0}, {SwaraSa, 0, 0},
	}

	bhairavAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraKomalRe, 1, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraShuddhaMa, 9, 0},
		{SwaraPa, 13, 0}, {SwaraKomalDha, 14, 0}, {SwaraShuddhaNi, 20, 0}, {SwaraSa, 0, 1},
	}
	bhairavAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraShuddhaNi, 20, 0}, {SwaraKomalDha, 14, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaMa, 9, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraKomalRe, 1, 0}, {SwaraSa, 0, 0},
	}
	bhairavPakad = []SwaraStep{
		{SwaraShuddhaGa, 7, 0}, {SwaraShuddhaMa, 9, 0}, {SwaraKomalDha, 14, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaMa, 9, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraKomalRe, 1, 0}, {SwaraSa, 0, 0},
	}

	bhairaviAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraKomalRe, 2, 0}, {SwaraKomalGa, 5, 0}, {SwaraShuddhaMa, 9, 0},
		{SwaraPa, 13, 0}, {SwaraKomalDha, 15, 0}, {SwaraKomalNi, 18, 0}, {SwaraSa, 0, 1},
	}
	bhairaviAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraKomalNi, 18, 0}, {SwaraKomalDha, 15, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaMa, 9, 0}, {SwaraKomalGa, 5, 0}, {SwaraKomalRe, 2, 0}, {SwaraSa, 0, 0},
	}
	bhairaviPakad = []SwaraStep{
		{SwaraShuddhaMa, 9, 0}, {SwaraKomalGa, 5, 0}, {SwaraKomalRe, 2, 0}, {SwaraSa, 0, 0},
		{SwaraKomalDha, 15, -1}, {SwaraKomalNi, 18, -1}, {SwaraSa, 0, 0},
	}

	bhimpalasiAroha = []SwaraStep{
		{SwaraKomalNi, 18, -1}, {SwaraSa, 0, 0}, {SwaraKomalGa, 6, 0}, {SwaraShuddhaMa, 9, 0},
		{SwaraPa, 13, 0}, {SwaraKomalNi, 18, 0}, {SwaraSa, 0, 1},
	}
	bhimpalasiAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraKomalNi, 18, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaMa, 9, 0}, {SwaraKomalGa, 6, 0}, {SwaraShuddhaRe, 3, 0}, {SwaraSa, 0, 0},
	}
	bhimpalasiPakad = []SwaraStep{
		{SwaraKomalNi, 18, -1}, {SwaraSa, 0, 0}, {SwaraShuddhaMa, 9, 0}, {SwaraKomalGa, 6, 0},
		{SwaraPa, 13, 0}, {SwaraShuddhaMa, 9, 0}, {SwaraKomalGa, 6, 0}, {SwaraShuddhaRe, 3, 0}, {SwaraSa, 0, 0},
	}

	darbariAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraKomalGa, 5, 0}, {SwaraShuddhaMa, 9, 0},
		{SwaraPa, 13, 0}, {SwaraKomalDha, 14, 0}, {SwaraKomalNi, 18, 0}, {SwaraSa, 0, 1},
	}
	darbariAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraKomalDha, 14, 0}, {SwaraKomalNi, 18, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaMa, 9, 0}, {SwaraPa, 13, 0}, {SwaraKomalGa, 5, 0}, {SwaraShuddhaMa, 9, 0},
		{SwaraShuddhaRe, 4, 0}, {SwaraSa, 0, 0},
	}
	darbariPakad = []SwaraStep{
		{SwaraKomalGa, 5, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraSa, 0, 0},
		{SwaraKomalDha, 14, -1}, {SwaraKomalNi, 18, -1}, {SwaraSa, 0, 0},
	}

	malkaunsAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraKomalGa, 5, 0}, {SwaraShuddhaMa, 9, 0},
		{SwaraKomalDha, 15, 0}, {SwaraKomalNi, 18, 0}, {SwaraSa, 0, 1},
	}
	malkaunsAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraKomalNi, 18, 0}, {SwaraKomalDha, 15, 0},
		{SwaraShuddhaMa, 9, 0}, {SwaraKomalGa, 5, 0}, {SwaraSa, 0, 0},
	}
	malkaunsPakad = []SwaraStep{
		{SwaraShuddhaMa, 9, 0}, {SwaraKomalGa, 5, 0}, {SwaraShuddhaMa, 9, 0}, {SwaraKomalDha, 15, 0},
		{SwaraKomalNi, 18, 0}, {SwaraKomalDha, 15, 0}, {SwaraShuddhaMa, 9, 0}, {SwaraKomalGa, 5, 0}, {SwaraSa, 0, 0},
	}

	bageshriAroha = []SwaraStep{
		{SwaraKomalNi, 18, -1}, {SwaraSa, 0, 0}, {SwaraKomalGa, 6, 0}, {SwaraShuddhaMa, 9, 0},
		{SwaraShuddhaDha, 16, 0}, {SwaraKomalNi, 18, 0}, {SwaraSa, 0, 1},
	}
	bageshriAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraKomalNi, 18, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraShuddhaMa, 9, 0},
		{SwaraPa, 13, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraShuddhaMa, 9, 0}, {SwaraKomalGa, 6, 0},
		{SwaraShuddhaRe, 3, 0}, {SwaraSa, 0, 0},
	}
	bageshriPakad = []SwaraStep{
		{SwaraShuddhaDha, 16, 0}, {SwaraKomalNi, 18, 0}, {SwaraSa, 0, 1}, {SwaraShuddhaMa, 9, 0},
		{SwaraShuddhaDha, 16, 0}, {SwaraShuddhaMa, 9, 0}, {SwaraKomalGa, 6, 0}, {SwaraShuddhaRe, 3, 0}, {SwaraSa, 0, 0},
	}

	khamajAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraShuddhaMa, 9, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaDha, 16, 0}, {SwaraShuddhaNi, 20, 0}, {SwaraSa, 0, 1},
	}
	khamajAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraKomalNi, 18, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaMa, 9, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraSa, 0, 0},
	}
	khamajPakad = []SwaraStep{
		{SwaraShuddhaGa, 7, 0}, {SwaraShuddhaMa, 9, 0}, {SwaraPa, 13, 0}, {SwaraShuddhaDha, 16, 0},
		{SwaraKomalNi, 18, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraPa, 13, 0}, {SwaraShuddhaMa, 9, 0}, {SwaraShuddhaGa, 7, 0},
	}

	todiAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraKomalRe, 1, 0}, {SwaraKomalGa, 5, 0}, {SwaraTivraMa, 12, 0},
		{SwaraKomalDha, 14, 0}, {SwaraShuddhaNi, 20, 0}, {SwaraSa, 0, 1},
	}
	todiAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraShuddhaNi, 20, 0}, {SwaraKomalDha, 14, 0}, {SwaraPa, 13, 0},
		{SwaraTivraMa, 12, 0}, {SwaraKomalGa, 5, 0}, {SwaraKomalRe, 1, 0}, {SwaraSa, 0, 0},
	}
	todiPakad = []SwaraStep{
		{SwaraKomalDha, 14, -1}, {SwaraShuddhaNi, 20, -1}, {SwaraSa, 0, 0}, {SwaraKomalRe, 1, 0},
		{SwaraKomalGa, 5, 0}, {SwaraKomalRe, 1, 0}, {SwaraSa, 0, 0},
	}

	kalyaniAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraTivraMa, 11, 0},
		{SwaraPa, 13, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraShuddhaNi, 20, 0}, {SwaraSa, 0, 1},
	}
	kalyaniPakad = []SwaraStep{
		{SwaraShuddhaGa, 7, 0}, {SwaraTivraMa, 11, 0}, {SwaraShuddhaDha, 16, 0},
		{SwaraShuddhaNi, 20, 0}, {SwaraSa, 0, 1},
	}

	shankarabharanamAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraShuddhaMa, 9, 0},
		{SwaraPa, 13, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraShuddhaNi, 20, 0}, {SwaraSa, 0, 1},
	}
	shankarabharanamAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraShuddhaNi, 20, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaMa, 9, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraSa, 0, 0},
	}

	kharaharapriyaAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraKomalGa, 6, 0}, {SwaraShuddhaMa, 9, 0},
		{SwaraPa, 13, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraKomalNi, 18, 0}, {SwaraSa, 0, 1},
	}
	kharaharapriyaAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraKomalNi, 18, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaMa, 9, 0}, {SwaraKomalGa, 6, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraSa, 0, 0},
	}

	mayamalavagowlaAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraKomalRe, 2, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraShuddhaMa, 9, 0},
		{SwaraPa, 13, 0}, {SwaraKomalDha, 15, 0}, {SwaraShuddhaNi, 20, 0}, {SwaraSa, 0, 1},
	}
	mayamalavagowlaAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraShuddhaNi, 20, 0}, {SwaraKomalDha, 15, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaMa, 9, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraKomalRe, 2, 0}, {SwaraSa, 0, 0},
	}

	mohanamAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraShuddhaGa, 7, 0},
		{SwaraPa, 13, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraSa, 0, 1},
	}
	mohanamAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraShuddhaDha, 16, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaGa, 7, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraSa, 0, 0},
	}

	hamsadhwaniAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraShuddhaGa, 7, 0},
		{SwaraPa, 13, 0}, {SwaraShuddhaNi, 20, 0}, {SwaraSa, 0, 1},
	}
	hamsadhwaniAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraShuddhaNi, 20, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaGa, 7, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraSa, 0, 0},
	}

	deshAroha = []SwaraStep{
		{SwaraSa, 0, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraShuddhaMa, 9, 0},
		{SwaraPa, 13, 0}, {SwaraShuddhaNi, 20, 0}, {SwaraSa, 0, 1},
	}
	deshAvaroha = []SwaraStep{
		{SwaraSa, 0, 1}, {SwaraKomalNi, 18, 0}, {SwaraShuddhaDha, 16, 0}, {SwaraPa, 13, 0},
		{SwaraShuddhaMa, 9, 0}, {SwaraShuddhaGa, 7, 0}, {SwaraShuddhaRe, 4, 0}, {SwaraSa, 0, 0},
	}

	canonicalRagasData = []Raga{
		{
			ID: RagaYaman, Name: "Yaman", Tradition: TraditionHindustani,
			Thaat: thaatPtr(ThaatKalyan), Melakarta: u8Ptr(65),
			Aroha: yamanAroha, Avaroha: yamanAvaroha,
			Vadi: SwaraShuddhaGa, Samvadi: SwaraShuddhaNi, Pakad: yamanPakad,
			Praahara: "First Prahar of Night (6 PM - 9 PM)",
		},
		{
			ID: RagaBhairav, Name: "Bhairav", Tradition: TraditionHindustani,
			Thaat: thaatPtr(ThaatBhairav), Melakarta: u8Ptr(15),
			Aroha: bhairavAroha, Avaroha: bhairavAvaroha,
			Vadi: SwaraKomalDha, Samvadi: SwaraKomalRe, Pakad: bhairavPakad,
			Praahara: "Early Morning (6 AM - 9 AM)",
		},
		{
			ID: RagaBhairavi, Name: "Bhairavi", Tradition: TraditionHindustani,
			Thaat: thaatPtr(ThaatBhairavi), Melakarta: u8Ptr(8),
			Aroha: bhairaviAroha, Avaroha: bhairaviAvaroha,
			Vadi: SwaraShuddhaMa, Samvadi: SwaraSa, Pakad: bhairaviPakad,
			Praahara: "Morning / Concluding Raga",
		},
		{
			ID: RagaBhimpalasi, Name: "Bhimpalasi", Tradition: TraditionHindustani,
			Thaat: thaatPtr(ThaatKafi), Melakarta: u8Ptr(22),
			Aroha: bhimpalasiAroha, Avaroha: bhimpalasiAvaroha,
			Vadi: SwaraShuddhaMa, Samvadi: SwaraSa, Pakad: bhimpalasiPakad,
			Praahara: "Afternoon (12 PM - 3 PM)",
		},
		{
			ID: RagaDarbariKanada, Name: "Darbari Kanada", Tradition: TraditionHindustani,
			Thaat: thaatPtr(ThaatAsavari), Melakarta: u8Ptr(20),
			Aroha: darbariAroha, Avaroha: darbariAvaroha,
			Vadi: SwaraShuddhaRe, Samvadi: SwaraPa, Pakad: darbariPakad,
			Praahara: "Midnight (12 AM - 3 AM)",
		},
		{
			ID: RagaMalkauns, Name: "Malkauns", Tradition: TraditionHindustani,
			Thaat: thaatPtr(ThaatBhairavi), Melakarta: nil,
			Aroha: malkaunsAroha, Avaroha: malkaunsAvaroha,
			Vadi: SwaraShuddhaMa, Samvadi: SwaraSa, Pakad: malkaunsPakad,
			Praahara: "Late Night (12 AM - 3 AM)",
		},
		{
			ID: RagaBageshri, Name: "Bageshri", Tradition: TraditionHindustani,
			Thaat: thaatPtr(ThaatKafi), Melakarta: u8Ptr(22),
			Aroha: bageshriAroha, Avaroha: bageshriAvaroha,
			Vadi: SwaraShuddhaMa, Samvadi: SwaraSa, Pakad: bageshriPakad,
			Praahara: "Second Prahar of Night (9 PM - 12 AM)",
		},
		{
			ID: RagaKhamaj, Name: "Khamaj", Tradition: TraditionHindustani,
			Thaat: thaatPtr(ThaatKhamaj), Melakarta: u8Ptr(28),
			Aroha: khamajAroha, Avaroha: khamajAvaroha,
			Vadi: SwaraShuddhaGa, Samvadi: SwaraShuddhaNi, Pakad: khamajPakad,
			Praahara: "Second Prahar of Night (9 PM - 12 AM)",
		},
		{
			ID: RagaTodi, Name: "Todi", Tradition: TraditionHindustani,
			Thaat: thaatPtr(ThaatTodi), Melakarta: u8Ptr(45),
			Aroha: todiAroha, Avaroha: todiAvaroha,
			Vadi: SwaraKomalDha, Samvadi: SwaraKomalGa, Pakad: todiPakad,
			Praahara: "Late Morning (9 AM - 12 PM)",
		},
		{
			ID: RagaKalyani, Name: "Kalyani", Tradition: TraditionCarnatic,
			Thaat: thaatPtr(ThaatKalyan), Melakarta: u8Ptr(65),
			Aroha: kalyaniAroha, Avaroha: yamanAvaroha,
			Vadi: SwaraShuddhaGa, Samvadi: SwaraShuddhaNi, Pakad: kalyaniPakad,
			Praahara: "Evening",
		},
		{
			ID: RagaShankarabharanam, Name: "Shankarabharanam", Tradition: TraditionCarnatic,
			Thaat: thaatPtr(ThaatBilawal), Melakarta: u8Ptr(29),
			Aroha: shankarabharanamAroha, Avaroha: shankarabharanamAvaroha,
			Vadi: SwaraShuddhaGa, Samvadi: SwaraShuddhaNi, Pakad: shankarabharanamAroha,
			Praahara: "Anytime",
		},
		{
			ID: RagaKharaharapriya, Name: "Kharaharapriya", Tradition: TraditionCarnatic,
			Thaat: thaatPtr(ThaatKafi), Melakarta: u8Ptr(22),
			Aroha: kharaharapriyaAroha, Avaroha: kharaharapriyaAvaroha,
			Vadi: SwaraShuddhaRe, Samvadi: SwaraPa, Pakad: kharaharapriyaAroha,
			Praahara: "Anytime",
		},
		{
			ID: RagaMayamalavagowla, Name: "Mayamalavagowla", Tradition: TraditionCarnatic,
			Thaat: thaatPtr(ThaatBhairav), Melakarta: u8Ptr(15),
			Aroha: mayamalavagowlaAroha, Avaroha: mayamalavagowlaAvaroha,
			Vadi: SwaraKomalRe, Samvadi: SwaraKomalDha, Pakad: mayamalavagowlaAroha,
			Praahara: "Dawn / Pedagogical",
		},
		{
			ID: RagaMohanam, Name: "Mohanam", Tradition: TraditionCarnatic,
			Thaat: thaatPtr(ThaatBilawal), Melakarta: u8Ptr(28),
			Aroha: mohanamAroha, Avaroha: mohanamAvaroha,
			Vadi: SwaraShuddhaGa, Samvadi: SwaraShuddhaDha, Pakad: mohanamAroha,
			Praahara: "Evening",
		},
		{
			ID: RagaHamsadhwani, Name: "Hamsadhwani", Tradition: TraditionCarnatic,
			Thaat: thaatPtr(ThaatBilawal), Melakarta: u8Ptr(29),
			Aroha: hamsadhwaniAroha, Avaroha: hamsadhwaniAvaroha,
			Vadi: SwaraShuddhaGa, Samvadi: SwaraShuddhaNi, Pakad: hamsadhwaniAroha,
			Praahara: "Evening / Invocation",
		},
		{
			ID: RagaDesh, Name: "Desh", Tradition: TraditionHindustani,
			Thaat: thaatPtr(ThaatKhamaj), Melakarta: u8Ptr(28),
			Aroha: deshAroha, Avaroha: deshAvaroha,
			Vadi: SwaraShuddhaRe, Samvadi: SwaraPa, Pakad: deshAvaroha,
			Praahara: "Second Prahar of Night (9 PM - 12 AM)",
		},
		{
			ID: RagaBhoopali, Name: "Bhoopali", Tradition: TraditionHindustani,
			Thaat: thaatPtr(ThaatKalyan), Melakarta: u8Ptr(65),
			Aroha: mohanamAroha, Avaroha: mohanamAvaroha,
			Vadi: SwaraShuddhaGa, Samvadi: SwaraShuddhaDha, Pakad: mohanamAvaroha,
			Praahara: "First Prahar of Night (6 PM - 9 PM)",
		},
	}
)

func cloneRaga(r Raga) Raga {
	out := r
	if r.Thaat != nil {
		tv := *r.Thaat
		out.Thaat = &tv
	}
	if r.Melakarta != nil {
		mv := *r.Melakarta
		out.Melakarta = &mv
	}
	out.Aroha = append([]SwaraStep(nil), r.Aroha...)
	out.Avaroha = append([]SwaraStep(nil), r.Avaroha...)
	out.Pakad = append([]SwaraStep(nil), r.Pakad...)
	return out
}

// CanonicalRagas returns an independent copy of the 17 canonical Hindustani and Carnatic ragas.
func CanonicalRagas() []Raga {
	out := make([]Raga, len(canonicalRagasData))
	for i, r := range canonicalRagasData {
		out[i] = cloneRaga(r)
	}
	return out
}

// GetRaga retrieves a canonical raga by RagaId (defaulting to Yaman if unknown).
func GetRaga(id RagaId) Raga {
	for _, r := range canonicalRagasData {
		if r.ID == id {
			return cloneRaga(r)
		}
	}
	return cloneRaga(canonicalRagasData[0])
}

func eqIgnoreASCIICase(a, b string) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range len(a) {
		ca := a[i]
		cb := b[i]
		if ca >= 'A' && ca <= 'Z' {
			ca += 'a' - 'A'
		}
		if cb >= 'A' && cb <= 'Z' {
			cb += 'a' - 'A'
		}
		if ca != cb {
			return false
		}
	}
	return true
}

// FindRagaByName finds a canonical raga by ASCII case-insensitive name (bounded, zero regex, CWE-1333).
func FindRagaByName(name string) (Raga, error) {
	trimmed := strings.TrimSpace(name)
	if trimmed == "" || len(trimmed) > 128 {
		return Raga{}, NewInvalidInputError("raga name must be 1..=128 bytes")
	}
	for _, r := range canonicalRagasData {
		if eqIgnoreASCIICase(r.Name, trimmed) {
			return cloneRaga(r), nil
		}
	}
	return Raga{}, NewInvalidInputError(fmt.Sprintf("unknown canonical raga '%s'", trimmed))
}

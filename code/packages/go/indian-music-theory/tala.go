package indianmusictheory

import (
	"fmt"
	"math"
)

// Tala Engine & Deterministic Tihai Solver (IND01).
//
// Models Hindustani and Carnatic rhythmic cycles (Tala):
//   - 12 Canonical Talas: Teental (16), Ektaal (12), Jhaptaal (10), Rupak (7),
//     Dadra (6), Keherwa (8), Ada Chautaal (14), Dhamar (14), Adi Tala (8),
//     Rupaka (3), Misra Chapu (7), Khanda Chapu (5).
//   - Subdivisions & Markers: Vibhag / Anga spans, Sam, Tali, Khali.
//   - Tempo & Subdivision: Laya (Vilambit, Madhya, Drut) and Layakari
//     (Barabar 1/1, Dugun 2/1, Tigun 3/1, Chaugun 4/1, Aadi 3/2, Kuadi 5/4, Biadi 7/4).
//   - Deterministic Tihai Solver: computes total_span = 3*p + 2*g,
//     cycles_spanned = ceil(total_span / T), and start_beat landing cleanly on Sam (0).

const (
	// MaxTalaBeats is the maximum allowed Tala cycle beat count (CWE-400).
	MaxTalaBeats uint64 = 1_000_000
	// MaxTihaiBeats is the maximum allowed Tihai phrase or gap beat count (CWE-400).
	MaxTihaiBeats uint64 = 1_000_000
	// MaxTihaiResults is the maximum Tihai candidate results returned by FindTihaiCandidates (CWE-400).
	MaxTihaiResults = 4096
)

// BeatMarkerKind enumerates beat accents within a Tala cycle (Avartan).
type BeatMarkerKind uint8

const (
	MarkerSam BeatMarkerKind = iota
	MarkerTali
	MarkerKhali
	MarkerBeat
)

// BeatMarker represents a beat marker within a Tala cycle.
type BeatMarker struct {
	Kind       BeatMarkerKind
	TaliNumber uint8
}

// AngaKindTag enumerates structural division types (Vibhag for Hindustani, Anga for Carnatic).
type AngaKindTag uint8

const (
	AngaVibhag AngaKindTag = iota
	AngaLaghu
	AngaDrutam
	AngaAnudrutam
	AngaChapu
)

// AngaKind describes a Tala division type.
type AngaKind struct {
	Tag        AngaKindTag
	LaghuCount uint8
}

// TalaDivision represents one structural division (Vibhag or Anga) inside a Tala.
type TalaDivision struct {
	Beats       uint8
	StartMarker BeatMarker
	Anga        AngaKind
}

// Laya enumerates classical tempo tiers.
type Laya uint8

const (
	LayaVilambit Laya = iota
	LayaMadhya
	LayaDrut
)

// DefaultBPM returns the canonical representative tempo in BPM for this Laya.
func (l Laya) DefaultBPM() float64 {
	switch l {
	case LayaVilambit:
		return 45.0
	case LayaMadhya:
		return 100.0
	case LayaDrut:
		return 200.0
	default:
		return 100.0
	}
}

// Layakari enumerates rhythmic density multipliers expressed as exact rational ratios.
type Layakari uint8

const (
	LayakariBarabar Layakari = iota
	LayakariDugun
	LayakariTigun
	LayakariChaugun
	LayakariAadi
	LayakariKuadi
	LayakariBiadi
)

// Ratio returns the exact rational speed multiplier for this Layakari.
func (l Layakari) Ratio() RationalRatio {
	switch l {
	case LayakariBarabar:
		return RationalRatio{1, 1}
	case LayakariDugun:
		return RationalRatio{2, 1}
	case LayakariTigun:
		return RationalRatio{3, 1}
	case LayakariChaugun:
		return RationalRatio{4, 1}
	case LayakariAadi:
		return RationalRatio{3, 2}
	case LayakariKuadi:
		return RationalRatio{5, 4}
	case LayakariBiadi:
		return RationalRatio{7, 4}
	default:
		return RationalRatio{1, 1}
	}
}

// TalaId identifies one of the 12 canonical Hindustani and Carnatic Talas.
type TalaId uint8

const (
	TalaTeental TalaId = iota
	TalaEktaal
	TalaJhaptaal
	TalaRupak
	TalaDadra
	TalaKeherwa
	TalaAdaChautaal
	TalaDhamar
	TalaAdiTala
	TalaRupakaCarnatic
	TalaMisraChapu
	TalaKhandaChapu
)

// Tala defines a canonical rhythmic cycle.
type Tala struct {
	ID         TalaId
	Name       string
	TotalBeats uint8
	Divisions  []TalaDivision
}

// BeatMarkersChecked expands the full per-beat marker sequence, rejecting
// division or total beat counts exceeding MaxTalaBeats (CWE-400).
func (t Tala) BeatMarkersChecked() ([]BeatMarker, error) {
	if uint64(len(t.Divisions)) > MaxTalaBeats {
		return nil, NewCapacityExceededError(fmt.Sprintf("tala divisions count %d exceeds MaxTalaBeats (%d)", len(t.Divisions), MaxTalaBeats))
	}
	var totalBeats uint64
	for _, div := range t.Divisions {
		totalBeats += uint64(div.Beats)
		if totalBeats > MaxTalaBeats {
			return nil, NewCapacityExceededError(fmt.Sprintf("tala beat count exceeds MaxTalaBeats (%d)", MaxTalaBeats))
		}
	}
	markers := make([]BeatMarker, 0, int(totalBeats))
	for _, div := range t.Divisions {
		for beatInDiv := range div.Beats {
			if beatInDiv == 0 {
				markers = append(markers, div.StartMarker)
			} else {
				markers = append(markers, BeatMarker{Kind: MarkerBeat})
			}
		}
	}
	return markers, nil
}

// BeatMarkers expands the full per-beat marker sequence, returning nil if the
// division or beat count exceeds MaxTalaBeats (CWE-400).
func (t Tala) BeatMarkers() []BeatMarker {
	markers, err := t.BeatMarkersChecked()
	if err != nil {
		return nil
	}
	return markers
}

// CycleDurationSeconds returns the duration of one Avartan (cycle) in seconds at bpm and layakari.
func (t Tala) CycleDurationSeconds(bpm float64, layakari Layakari) (float64, error) {
	if t.TotalBeats == 0 {
		return 0, NewInvalidInputError("tala total_beats must be >= 1")
	}
	if !isFinite(bpm) || bpm < 10.0 || bpm > 1000.0 {
		return 0, NewInvalidInputError(fmt.Sprintf("bpm must be finite and within [10.0, 1000.0], got %g", bpm))
	}
	mult := layakari.Ratio().ToFloat64()
	secs := float64(t.TotalBeats) * 60.0 / (bpm * mult)
	if !isFinite(secs) || secs <= 0.0 {
		return 0, NewOverflowError("invalid cycle duration")
	}
	return secs, nil
}

var (
	samMarker   = BeatMarker{Kind: MarkerSam}
	khaliMarker = BeatMarker{Kind: MarkerKhali}
	vibhagAnga  = AngaKind{Tag: AngaVibhag}
	drutamAnga  = AngaKind{Tag: AngaDrutam}
	chapuAnga   = AngaKind{Tag: AngaChapu}

	teentalDivs = []TalaDivision{
		{4, samMarker, vibhagAnga},
		{4, BeatMarker{Kind: MarkerTali, TaliNumber: 2}, vibhagAnga},
		{4, khaliMarker, vibhagAnga},
		{4, BeatMarker{Kind: MarkerTali, TaliNumber: 3}, vibhagAnga},
	}
	ektaalDivs = []TalaDivision{
		{2, samMarker, vibhagAnga},
		{2, khaliMarker, vibhagAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 2}, vibhagAnga},
		{2, khaliMarker, vibhagAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 3}, vibhagAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 4}, vibhagAnga},
	}
	jhaptaalDivs = []TalaDivision{
		{2, samMarker, vibhagAnga},
		{3, BeatMarker{Kind: MarkerTali, TaliNumber: 2}, vibhagAnga},
		{2, khaliMarker, vibhagAnga},
		{3, BeatMarker{Kind: MarkerTali, TaliNumber: 3}, vibhagAnga},
	}
	rupakDivs = []TalaDivision{
		// Rupak uniquely begins with Khali at Sam (beat 0).
		{3, khaliMarker, vibhagAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 2}, vibhagAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 3}, vibhagAnga},
	}
	dadraDivs = []TalaDivision{
		{3, samMarker, vibhagAnga},
		{3, khaliMarker, vibhagAnga},
	}
	keherwaDivs = []TalaDivision{
		{4, samMarker, vibhagAnga},
		{4, khaliMarker, vibhagAnga},
	}
	adaChautaalDivs = []TalaDivision{
		{2, samMarker, vibhagAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 2}, vibhagAnga},
		{2, khaliMarker, vibhagAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 3}, vibhagAnga},
		{2, khaliMarker, vibhagAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 4}, vibhagAnga},
		{2, khaliMarker, vibhagAnga},
	}
	dhamarDivs = []TalaDivision{
		{5, samMarker, vibhagAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 2}, vibhagAnga},
		{3, khaliMarker, vibhagAnga},
		{4, BeatMarker{Kind: MarkerTali, TaliNumber: 3}, vibhagAnga},
	}
	adiTalaDivs = []TalaDivision{
		{4, samMarker, AngaKind{Tag: AngaLaghu, LaghuCount: 4}},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 2}, drutamAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 3}, drutamAnga},
	}
	rupakaCarnaticDivs = []TalaDivision{
		{1, samMarker, drutamAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 2}, AngaKind{Tag: AngaLaghu, LaghuCount: 4}},
	}
	misraChapuDivs = []TalaDivision{
		{3, samMarker, chapuAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 2}, chapuAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 3}, chapuAnga},
	}
	khandaChapuDivs = []TalaDivision{
		{2, samMarker, chapuAnga},
		{1, BeatMarker{Kind: MarkerTali, TaliNumber: 2}, chapuAnga},
		{2, BeatMarker{Kind: MarkerTali, TaliNumber: 3}, chapuAnga},
	}

	canonicalTalasData = []Tala{
		{TalaTeental, "Teental", 16, teentalDivs},
		{TalaEktaal, "Ektaal", 12, ektaalDivs},
		{TalaJhaptaal, "Jhaptaal", 10, jhaptaalDivs},
		{TalaRupak, "Rupak", 7, rupakDivs},
		{TalaDadra, "Dadra", 6, dadraDivs},
		{TalaKeherwa, "Keherwa", 8, keherwaDivs},
		{TalaAdaChautaal, "Ada Chautaal", 14, adaChautaalDivs},
		{TalaDhamar, "Dhamar", 14, dhamarDivs},
		{TalaAdiTala, "Adi Tala", 8, adiTalaDivs},
		{TalaRupakaCarnatic, "Rupaka", 3, rupakaCarnaticDivs},
		{TalaMisraChapu, "Misra Chapu", 7, misraChapuDivs},
		{TalaKhandaChapu, "Khanda Chapu", 5, khandaChapuDivs},
	}
)

func cloneTala(t Tala) Tala {
	out := t
	out.Divisions = append([]TalaDivision(nil), t.Divisions...)
	return out
}

// CanonicalTalas returns an independent copy of all 12 canonical Hindustani and Carnatic Talas.
func CanonicalTalas() []Tala {
	out := make([]Tala, len(canonicalTalasData))
	for i, t := range canonicalTalasData {
		out[i] = cloneTala(t)
	}
	return out
}

// GetTala looks up a canonical Tala by TalaId (defaulting to Teental if unknown).
func GetTala(id TalaId) Tala {
	for _, t := range canonicalTalasData {
		if t.ID == id {
			return cloneTala(t)
		}
	}
	return cloneTala(canonicalTalasData[0])
}

// TihaiPlan is the solution emitted by TihaiSolve for a 3-repetition Tihai (3*palla + 2*dam).
type TihaiPlan struct {
	TotalSpan     uint64
	CyclesSpanned uint64
	StartBeat     uint64
}

func checkedMulU64(a, b uint64) (uint64, bool) {
	if a == 0 || b == 0 {
		return 0, true
	}
	if a > math.MaxUint64/b {
		return 0, false
	}
	return a * b, true
}

func checkedAddU64(a, b uint64) (uint64, bool) {
	if a > math.MaxUint64-b {
		return 0, false
	}
	return a + b, true
}

// TihaiSolve deterministically solves a Tihai landing cleanly on Sam (0) with
// checked arithmetic (Warrant-bound).
func TihaiSolve(totalBeats, phraseBeats, gapBeats uint64) (TihaiPlan, error) {
	if totalBeats == 0 || totalBeats > MaxTalaBeats {
		return TihaiPlan{}, NewInvalidInputError(fmt.Sprintf("total_beats must be in 1..=%d, got %d", MaxTalaBeats, totalBeats))
	}
	if phraseBeats == 0 || phraseBeats > MaxTihaiBeats {
		return TihaiPlan{}, NewInvalidInputError(fmt.Sprintf("phrase_beats must be in 1..=%d, got %d", MaxTihaiBeats, phraseBeats))
	}
	if gapBeats > MaxTihaiBeats {
		return TihaiPlan{}, NewInvalidInputError(fmt.Sprintf("gap_beats must be <= %d, got %d", MaxTihaiBeats, gapBeats))
	}

	p3, ok := checkedMulU64(phraseBeats, 3)
	if !ok {
		return TihaiPlan{}, NewOverflowError("phrase_beats * 3 overflow")
	}
	g2, ok := checkedMulU64(gapBeats, 2)
	if !ok {
		return TihaiPlan{}, NewOverflowError("gap_beats * 2 overflow")
	}
	totalSpan, ok := checkedAddU64(p3, g2)
	if !ok {
		return TihaiPlan{}, NewOverflowError("tihai total_span overflow")
	}

	num, ok := checkedAddU64(totalSpan, totalBeats-1)
	if !ok {
		return TihaiPlan{}, NewOverflowError("tihai cycles numerator overflow")
	}
	cyclesSpanned := num / totalBeats
	cycleTotal, ok := checkedMulU64(cyclesSpanned, totalBeats)
	if !ok {
		return TihaiPlan{}, NewOverflowError("tihai cycle_total overflow")
	}
	startBeat := (cycleTotal - totalSpan) % totalBeats

	return TihaiPlan{
		TotalSpan:     totalSpan,
		CyclesSpanned: cyclesSpanned,
		StartBeat:     startBeat,
	}, nil
}

// TihaiCandidate represents one valid (PhraseBeats, GapBeats, TihaiPlan) tuple.
type TihaiCandidate struct {
	PhraseBeats uint64
	GapBeats    uint64
	Plan        TihaiPlan
}

// FindTihaiCandidates enumerates valid Tihai candidates for a cycle length (bounded).
func FindTihaiCandidates(totalBeats, maxCycles, maxGap uint64, exactSamStartOnly bool) ([]TihaiCandidate, error) {
	if totalBeats == 0 || totalBeats > MaxTalaBeats {
		return nil, NewInvalidInputError("total_beats must be in 1..=MAX_TALA_BEATS")
	}
	if maxCycles == 0 || maxCycles > 64 {
		return nil, NewInvalidInputError("max_cycles must be in 1..=64")
	}
	if maxGap > 128 {
		return nil, NewInvalidInputError("max_gap must be <= 128")
	}

	maxSpan := MaxTihaiBeats
	if totalBeats <= MaxTihaiBeats/maxCycles {
		prod := totalBeats * maxCycles
		if prod < maxSpan {
			maxSpan = prod
		}
	}
	var results []TihaiCandidate
	maxPhrase := maxSpan / 3

	for phrase := uint64(1); phrase <= maxPhrase; phrase++ {
		for gap := uint64(0); gap <= maxGap; gap++ {
			span := 3*phrase + 2*gap
			if span > maxSpan {
				break
			}
			plan, err := TihaiSolve(totalBeats, phrase, gap)
			if err != nil {
				return nil, err
			}
			if exactSamStartOnly && plan.StartBeat != 0 {
				continue
			}
			if len(results) >= MaxTihaiResults {
				return results, nil
			}
			results = append(results, TihaiCandidate{
				PhraseBeats: phrase,
				GapBeats:    gap,
				Plan:        plan,
			})
		}
	}

	return results, nil
}

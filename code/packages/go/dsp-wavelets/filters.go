package dspwavelets

// Tabulated wavelet filter coefficients (DSP06).
//
// Each entry stores the analysis lowpass filter h (dec_lo) normalized such that
// sum(h[i]) = sqrt(2) and sum(h[i]^2) = 1. The companion analysis highpass filter
// g is derived via the quadrature mirror filter (QMF) relation:
//
//	g[i] = (-1)^i * h[L - 1 - i]
//
// which guarantees the Smith-Barnwell perfect-reconstruction conditions under
// orthogonal synthesis.

// Daubechies Db2 (4 taps, 2 vanishing moments).
var db2DecLo = []float32{
	-0.12940952,
	0.22414386,
	0.8365163,
	0.4829629,
}

// Daubechies Db4 (8 taps, 4 vanishing moments).
var db4DecLo = []float32{
	-0.010597402,
	0.03288301,
	0.030841382,
	-0.18703482,
	-0.02798377,
	0.6308808,
	0.71484655,
	0.23037781,
}

// Daubechies Db6 (12 taps, 6 vanishing moments).
var db6DecLo = []float32{
	0.11154074,
	0.4946239,
	0.7511339,
	0.31525034,
	-0.2262647,
	-0.12976687,
	0.097501606,
	0.027522866,
	-0.03158204,
	0.0005538422,
	0.0047772573,
	-0.0010773011,
}

// Daubechies Db8 (16 taps, 8 vanishing moments).
var db8DecLo = []float32{
	0.05441584,
	0.3128716,
	0.67563075,
	0.5853547,
	-0.015829105,
	-0.28401554,
	0.00047248456,
	0.12874743,
	-0.0173693,
	-0.044088256,
	0.0139810275,
	0.008746094,
	-0.004870353,
	-0.00039174038,
	0.0006754494,
	-0.00011747678,
}

// Symlet Sym4 (8 taps, 4 vanishing moments).
var sym4DecLo = []float32{
	-0.075765714,
	-0.029635528,
	0.49761868,
	0.8037388,
	0.2978578,
	-0.099219546,
	-0.012603967,
	0.0322231,
}

// Coiflet Coif1 (6 taps).
var coif1DecLo = []float32{
	-0.015655728,
	-0.07273262,
	0.38486484,
	0.852572,
	0.33789766,
	-0.07273262,
}

// analysisLowpass returns the tabulated analysis lowpass filter h for w,
// or nil if (family, order) is not in the supported orthogonal table.
func analysisLowpass(w WaveletType) []float32 {
	switch w.Kind {
	case WaveletKindDaubechies:
		switch w.Order {
		case 2:
			return db2DecLo
		case 4:
			return db4DecLo
		case 6:
			return db6DecLo
		case 8:
			return db8DecLo
		}
	case WaveletKindSymlets:
		if w.Order == 4 {
			return sym4DecLo
		}
	case WaveletKindCoiflets:
		if w.Order == 1 {
			return coif1DecLo
		}
	}
	return nil
}

// qmfHighpass derives the quadrature mirror analysis highpass filter g from h:
// g[i] = (-1)^i * h[L - 1 - i].
func qmfHighpass(h []float32) []float32 {
	l := len(h)
	g := make([]float32, l)
	for i := 0; i < l; i++ {
		rev := h[l-1-i]
		if i&1 == 0 {
			g[i] = rev
		} else {
			g[i] = -rev
		}
	}
	return g
}

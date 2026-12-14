package dspwavelets

import "fmt"

// Separable 2-D Discrete Wavelet Transform (DSP06 Phase 4).
//
// Each decomposition level applies 1-D DWT along every row to yield (L, H),
// then applies 1-D DWT down every column of L and H to yield the four sub-bands
// (LL, HL, LH, HH). Output is concatenated from coarsest to finest:
//
//	[LL_J | HL_J | LH_J | HH_J | HL_{J-1} | LH_{J-1} | HH_{J-1} | ... | HL_1 | LH_1 | HH_1]

type dim2D struct {
	rows int
	cols int
}

// DWT2D computes the forward separable 2-D DWT on a row-major [nRows, nCols] image.
// Supports orthogonal wavelets (Haar, Db2/4/6/8, Sym4, Coif1) under BoundaryPeriodic.
func DWT2D(image []float32, nRows, nCols uint32, wavelet WaveletType, levels uint32, boundary WaveletBoundary) ([]float32, error) {
	if err := validate2DInputs(image, nRows, nCols, levels); err != nil {
		return nil, err
	}
	if err := check2DSupported(wavelet, boundary); err != nil {
		return nil, err
	}
	if _, err := check2DLevelDims(int(nRows), int(nCols), wavelet, levels); err != nil {
		return nil, err
	}

	current := make([]float32, len(image))
	copy(current, image)
	curRows := int(nRows)
	curCols := int(nCols)

	type detailLevel struct {
		hl []float32
		lh []float32
		hh []float32
	}
	detailsReversed := make([]detailLevel, 0, int(levels))

	for level := uint32(0); level < levels; level++ {
		ll, hl, lh, hh, err := dwt2DOneLevel(current, curRows, curCols, wavelet, boundary)
		if err != nil {
			return nil, err
		}
		detailsReversed = append(detailsReversed, detailLevel{hl: hl, lh: lh, hh: hh})
		curRows = divCeil2(curRows)
		curCols = divCeil2(curCols)
		current = ll
	}

	totalLen := len(current)
	for _, d := range detailsReversed {
		var ok bool
		totalLen, ok = checkedAdd(totalLen, len(d.hl))
		if ok {
			totalLen, ok = checkedAdd(totalLen, len(d.lh))
		}
		if ok {
			totalLen, ok = checkedAdd(totalLen, len(d.hh))
		}
		if !ok {
			return nil, newErr(ErrInvalidParam, "2-D DWT output length overflow")
		}
	}

	out := make([]float32, 0, totalLen)
	out = append(out, current...)
	for i := len(detailsReversed) - 1; i >= 0; i-- {
		out = append(out, detailsReversed[i].hl...)
		out = append(out, detailsReversed[i].lh...)
		out = append(out, detailsReversed[i].hh...)
	}
	return out, nil
}

// IDWT2D reverses DWT2D to reconstruct the [nRows, nCols] row-major image.
func IDWT2D(coeffs []float32, nRows, nCols uint32, wavelet WaveletType, levels uint32, boundary WaveletBoundary) ([]float32, error) {
	if len(coeffs) == 0 {
		return nil, newErr(ErrEmptySignal, "")
	}
	maxCoeffs, ok := checkedMul(MaxSamples, 4)
	if !ok || len(coeffs) > maxCoeffs {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("coeffs length %d exceeds 4*MaxSamples %d", len(coeffs), maxCoeffs))
	}
	if nRows == 0 || nCols == 0 {
		return nil, newErr(ErrInvalidParam, "n_rows and n_cols must be > 0")
	}
	if uint64(nRows) > uint64(MaxSamples) || uint64(nCols) > uint64(MaxSamples) {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("image dimension %dx%d exceeds MaxSamples %d", nRows, nCols, MaxSamples))
	}
	totalPixels, ok := checkedMul(int(nRows), int(nCols))
	if !ok || totalPixels > MaxSamples {
		return nil, newErr(ErrInvalidParam, fmt.Sprintf("total image pixels exceed MaxSamples %d", MaxSamples))
	}
	for _, c := range coeffs {
		if !isFinite32(c) {
			return nil, newErr(ErrInvalidCoefficients, "coeffs contains non-finite floats (NaN or Inf)")
		}
	}
	if err := checkLevels(levels); err != nil {
		return nil, err
	}
	if err := check2DSupported(wavelet, boundary); err != nil {
		return nil, err
	}

	levelDims, err := check2DLevelDims(int(nRows), int(nCols), wavelet, levels)
	if err != nil {
		return nil, err
	}

	llRows := levelDims[int(levels)].rows
	llCols := levelDims[int(levels)].cols
	expectedTotal, ok := checkedMul(llRows, llCols)
	if !ok {
		return nil, newErr(ErrInvalidParam, "2-D IDWT coeff size overflow")
	}
	for j := 1; j <= int(levels); j++ {
		bandPixels, ok1 := checkedMul(levelDims[j].rows, levelDims[j].cols)
		levelDetail, ok2 := checkedMul(bandPixels, 3)
		sum, ok3 := checkedAdd(expectedTotal, levelDetail)
		if !ok1 || !ok2 || !ok3 {
			return nil, newErr(ErrInvalidParam, "2-D IDWT coeff size overflow")
		}
		expectedTotal = sum
	}
	if len(coeffs) != expectedTotal {
		return nil, newErr(ErrInvalidCoefficients, fmt.Sprintf(
			"coeffs length %d != expected %d for n_rows=%d, n_cols=%d, levels=%d",
			len(coeffs), expectedTotal, nRows, nCols, levels,
		))
	}

	offset := 0
	llLen := llRows * llCols
	ll := make([]float32, llLen)
	copy(ll, coeffs[offset:offset+llLen])
	offset += llLen

	for j := int(levels); j >= 1; j-- {
		rj, cj := levelDims[j].rows, levelDims[j].cols
		bandLen := rj * cj
		hl := coeffs[offset : offset+bandLen]
		offset += bandLen
		lh := coeffs[offset : offset+bandLen]
		offset += bandLen
		hh := coeffs[offset : offset+bandLen]
		offset += bandLen
		target := levelDims[j-1]
		ll, err = idwt2DOneLevel(ll, hl, lh, hh, rj, cj, target.rows, target.cols, wavelet, boundary)
		if err != nil {
			return nil, err
		}
	}
	return ll, nil
}

func validate2DInputs(image []float32, nRows, nCols, levels uint32) error {
	if len(image) == 0 {
		return newErr(ErrEmptySignal, "")
	}
	if len(image) > MaxSamples {
		return newErr(ErrInvalidParam, fmt.Sprintf("image length %d exceeds MaxSamples %d", len(image), MaxSamples))
	}
	if nRows == 0 || nCols == 0 {
		return newErr(ErrInvalidParam, "n_rows and n_cols must be > 0")
	}
	if uint64(nRows) > uint64(MaxSamples) || uint64(nCols) > uint64(MaxSamples) {
		return newErr(ErrInvalidParam, fmt.Sprintf("image dimension %dx%d exceeds MaxSamples %d", nRows, nCols, MaxSamples))
	}
	totalPixels, ok := checkedMul(int(nRows), int(nCols))
	if !ok || totalPixels > MaxSamples {
		return newErr(ErrInvalidParam, fmt.Sprintf("total image pixels exceed MaxSamples %d", MaxSamples))
	}
	for _, x := range image {
		if !isFinite32(x) {
			return newErr(ErrInvalidParam, "image contains non-finite floats (NaN or Inf)")
		}
	}
	if len(image) != totalPixels {
		return newErr(ErrInvalidParam, fmt.Sprintf(
			"image length %d does not match n_rows x n_cols = %d x %d = %d",
			len(image), nRows, nCols, totalPixels,
		))
	}
	return checkLevels(levels)
}

func check2DSupported(wavelet WaveletType, boundary WaveletBoundary) error {
	if boundary != BoundaryPeriodic {
		return newErr(ErrInvalidParam, fmt.Sprintf("2-D DWT supports Periodic boundary only (got %s)", boundary))
	}
	switch wavelet.Kind {
	case WaveletKindHaar, WaveletKindDaubechies, WaveletKindSymlets, WaveletKindCoiflets:
		return checkSupportedWavelet(wavelet)
	default:
		return newErr(ErrInvalidParam, fmt.Sprintf("2-D DWT supports orthogonal wavelets only (got %s)", wavelet))
	}
}

func check2DLevelDims(nRows, nCols int, wavelet WaveletType, levels uint32) ([]dim2D, error) {
	levelDims := forwardLevelDims(nRows, nCols, levels)
	filterLen := filterLengthFor(wavelet)
	shift := levels - 1
	if shift > MaxWaveletLevels {
		shift = MaxWaveletLevels
	}
	minDim := 1 << shift
	coarsestIn := levelDims[int(levels-1)]
	if coarsestIn.rows < filterLen || coarsestIn.cols < filterLen || nRows < minDim || nCols < minDim {
		return nil, newErr(ErrSignalTooShort, fmt.Sprintf(
			"image %dx%d too small for %d levels of %s (min_dim=%d, filter_len=%d)",
			nRows, nCols, levels, wavelet, minDim, filterLen,
		))
	}
	return levelDims, nil
}

func forwardLevelDims(nRows, nCols int, levels uint32) []dim2D {
	dims := make([]dim2D, 0, int(levels)+1)
	dims = append(dims, dim2D{rows: nRows, cols: nCols})
	r, c := nRows, nCols
	for i := uint32(0); i < levels; i++ {
		r = divCeil2(r)
		c = divCeil2(c)
		dims = append(dims, dim2D{rows: r, cols: c})
	}
	return dims
}

func dwt2DOneLevel(image []float32, nRows, nCols int, wavelet WaveletType, boundary WaveletBoundary) ([]float32, []float32, []float32, []float32, error) {
	halfCols := divCeil2(nCols)
	halfRows := divCeil2(nRows)
	rowSubLen, ok := checkedMul(nRows, halfCols)
	if !ok {
		return nil, nil, nil, nil, newErr(ErrInvalidParam, "2-D row sub-band overflow")
	}
	bandLen, ok := checkedMul(halfRows, halfCols)
	if !ok {
		return nil, nil, nil, nil, newErr(ErrInvalidParam, "2-D sub-band overflow")
	}

	lRows := make([]float32, 0, rowSubLen)
	hRows := make([]float32, 0, rowSubLen)
	for r := 0; r < nRows; r++ {
		row := image[r*nCols : (r+1)*nCols]
		rowCoeffs, err := DWT1D(row, wavelet, 1, boundary)
		if err != nil {
			return nil, nil, nil, nil, err
		}
		lRows = append(lRows, rowCoeffs[:halfCols]...)
		hRows = append(hRows, rowCoeffs[halfCols:2*halfCols]...)
	}

	ll := make([]float32, bandLen)
	hl := make([]float32, bandLen)
	lh := make([]float32, bandLen)
	hh := make([]float32, bandLen)
	colBuf := make([]float32, nRows)

	for c := 0; c < halfCols; c++ {
		for r := 0; r < nRows; r++ {
			colBuf[r] = lRows[r*halfCols+c]
		}
		colCoeffs, err := DWT1D(colBuf, wavelet, 1, boundary)
		if err != nil {
			return nil, nil, nil, nil, err
		}
		for r := 0; r < halfRows; r++ {
			ll[r*halfCols+c] = colCoeffs[r]
			lh[r*halfCols+c] = colCoeffs[halfRows+r]
		}

		for r := 0; r < nRows; r++ {
			colBuf[r] = hRows[r*halfCols+c]
		}
		colCoeffs, err = DWT1D(colBuf, wavelet, 1, boundary)
		if err != nil {
			return nil, nil, nil, nil, err
		}
		for r := 0; r < halfRows; r++ {
			hl[r*halfCols+c] = colCoeffs[r]
			hh[r*halfCols+c] = colCoeffs[halfRows+r]
		}
	}

	return ll, hl, lh, hh, nil
}

func idwt2DOneLevel(ll, hl, lh, hh []float32, bandRows, bandCols, targetRows, targetCols int, wavelet WaveletType, boundary WaveletBoundary) ([]float32, error) {
	subLen, ok := checkedMul(targetRows, bandCols)
	if !ok {
		return nil, newErr(ErrInvalidParam, "2-D IDWT sub-band overflow")
	}
	colCoeffsLen, ok := checkedMul(bandRows, 2)
	if !ok {
		return nil, newErr(ErrInvalidParam, "2-D IDWT col_coeffs overflow")
	}
	outLen, ok := checkedMul(targetRows, targetCols)
	if !ok {
		return nil, newErr(ErrInvalidParam, "2-D IDWT output overflow")
	}
	rowCoeffsLen, ok := checkedMul(bandCols, 2)
	if !ok {
		return nil, newErr(ErrInvalidParam, "2-D IDWT row_coeffs overflow")
	}

	lRows := make([]float32, subLen)
	hRows := make([]float32, subLen)
	colCoeffs := make([]float32, colCoeffsLen)

	for c := 0; c < bandCols; c++ {
		for r := 0; r < bandRows; r++ {
			colCoeffs[r] = ll[r*bandCols+c]
			colCoeffs[bandRows+r] = lh[r*bandCols+c]
		}
		col, err := IDWT1D(colCoeffs, wavelet, 1, boundary, uint32(targetRows))
		if err != nil {
			return nil, err
		}
		for r := 0; r < targetRows; r++ {
			lRows[r*bandCols+c] = col[r]
		}

		for r := 0; r < bandRows; r++ {
			colCoeffs[r] = hl[r*bandCols+c]
			colCoeffs[bandRows+r] = hh[r*bandCols+c]
		}
		col, err = IDWT1D(colCoeffs, wavelet, 1, boundary, uint32(targetRows))
		if err != nil {
			return nil, err
		}
		for r := 0; r < targetRows; r++ {
			hRows[r*bandCols+c] = col[r]
		}
	}

	out := make([]float32, outLen)
	rowCoeffs := make([]float32, rowCoeffsLen)
	for r := 0; r < targetRows; r++ {
		for c := 0; c < bandCols; c++ {
			rowCoeffs[c] = lRows[r*bandCols+c]
			rowCoeffs[bandCols+c] = hRows[r*bandCols+c]
		}
		row, err := IDWT1D(rowCoeffs, wavelet, 1, boundary, uint32(targetCols))
		if err != nil {
			return nil, err
		}
		copy(out[r*targetCols:(r+1)*targetCols], row)
	}
	return out, nil
}

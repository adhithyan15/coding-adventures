package dspdct

// DCT2D computes the forward 2-D Discrete Cosine Transform on a row-major
// [height, width] real image via separable row-then-column 1-D DCT passes.
func DCT2D(image []float32, height, width uint32, dctType DctType, norm DctNorm) ([]float32, error) {
	return apply2D(image, height, width, dctType, norm, func(line []float32) ([]float32, error) {
		return DCT(line, dctType, norm)
	})
}

// IDCT2D computes the inverse 2-D Discrete Cosine Transform on a row-major
// [height, width] real coefficient buffer.
func IDCT2D(image []float32, height, width uint32, dctType DctType, norm DctNorm) ([]float32, error) {
	return apply2D(image, height, width, dctType, norm, func(line []float32) ([]float32, error) {
		return IDCT(line, dctType, norm)
	})
}

func apply2D(
	image []float32,
	height, width uint32,
	dctType DctType,
	norm DctNorm,
	op func([]float32) ([]float32, error),
) ([]float32, error) {
	if height == 0 || width == 0 {
		return nil, errInvalidf("2-D DCT requires non-zero dimensions; got %dx%d", height, width)
	}
	h := int(height)
	w := int(width)
	if h > MaxDCTLen || w > MaxDCTLen {
		return nil, errInvalidf("dimension exceeds MaxDCTLen (%d): %dx%d", MaxDCTLen, h, w)
	}
	expectedLen, ok := checkedMul(h, w)
	if !ok {
		return nil, errInvalidf("image dimensions overflow: %dx%d", h, w)
	}
	if expectedLen > MaxSamples {
		return nil, errInvalidf("image sample count %d exceeds MaxSamples (%d)", expectedLen, MaxSamples)
	}
	if len(image) == 0 {
		return nil, errEmpty()
	}
	if len(image) != expectedLen {
		return nil, errInvalidf("image length %d does not match %dx%d = %d", len(image), h, w, expectedLen)
	}
	if !dctType.Valid() {
		return nil, errInvalidf("invalid DCT type %d; expected 1..4", dctType)
	}
	if !norm.Valid() {
		return nil, errInvalidf("invalid DCT norm %d; expected 0 (none) or 1 (ortho)", norm)
	}
	if dctType == DctTypeI && (h < 2 || w < 2) {
		return nil, errInvalidf("2-D DCT-I requires height >= 2 and width >= 2; got %dx%d", h, w)
	}
	if err := validateFinite(image); err != nil {
		return nil, err
	}

	// Row pass.
	intermediate := make([]float32, expectedLen)
	for r := 0; r < h; r++ {
		row := image[r*w : (r+1)*w]
		rowOut, err := op(row)
		if err != nil {
			return nil, err
		}
		copy(intermediate[r*w:(r+1)*w], rowOut)
	}

	// Column pass.
	out := make([]float32, expectedLen)
	colBuf := make([]float32, h)
	for c := 0; c < w; c++ {
		for r := 0; r < h; r++ {
			colBuf[r] = intermediate[r*w+c]
		}
		colOut, err := op(colBuf)
		if err != nil {
			return nil, err
		}
		for r := 0; r < h; r++ {
			out[r*w+c] = colOut[r]
		}
	}

	if err := sanitizeSlice(out); err != nil {
		return nil, err
	}
	return out, nil
}

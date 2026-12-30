package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"image/png"
	"io"
	"os/exec"
	"path/filepath"
	"time"
)

const (
	swiftUIButtonID     = "mosaic-pkg-toolkit/src/Button"
	swiftUIInputLimit   = 8 * 1024
	swiftUIOutputLimit  = 1024 * 1024
	swiftUIRenderBudget = 5 * time.Second
)

func newSwiftUIButtonPreview(path string) (func(context.Context, *Story) ([]byte, error), error) {
	absolutePath, err := filepath.Abs(path)
	if err != nil {
		return nil, err
	}
	executable, err := exec.LookPath(absolutePath)
	if err != nil {
		return nil, err
	}

	worker := make(chan struct{}, 1)
	return func(ctx context.Context, story *Story) ([]byte, error) {
		select {
		case worker <- struct{}{}:
			defer func() { <-worker }()
		default:
			return nil, errors.New("SwiftUI preview worker is busy")
		}

		fixtures, err := swiftUIButtonFixtures(story)
		if err != nil {
			return nil, err
		}

		ctx, cancel := context.WithTimeout(ctx, swiftUIRenderBudget)
		defer cancel()
		cmd := exec.CommandContext(ctx, executable)
		cmd.WaitDelay = time.Second
		cmd.Stdin = bytes.NewReader(fixtures)
		var output swiftUIWorkerOutput
		cmd.Stdout = &output
		if err := cmd.Run(); err != nil {
			return nil, errors.New("SwiftUI preview worker failed to render this story")
		}
		return swiftUIButtonPNG(output.buffer.Bytes())
	}, nil
}

func swiftUIButtonFixtures(story *Story) ([]byte, error) {
	slots := make(map[string]interface{}, 4)
	if story != nil {
		for _, key := range []string{"label", "variant", "size", "disabled"} {
			if value, exists := story.Fixtures[key]; exists {
				slots[key] = value
			}
		}
	}
	fixtures, err := json.Marshal(slots)
	if err != nil || len(fixtures) > swiftUIInputLimit {
		return nil, errors.New("SwiftUI Button fixtures exceed the worker's input contract")
	}
	return fixtures, nil
}

func swiftUIButtonPNG(output []byte) ([]byte, error) {
	config, err := png.DecodeConfig(bytes.NewReader(output))
	if err != nil || config.Width != 400 || config.Height != 300 {
		return nil, errors.New("SwiftUI preview worker returned an invalid 400 × 300 PNG")
	}
	if _, err := png.Decode(bytes.NewReader(output)); err != nil {
		return nil, errors.New("SwiftUI preview worker returned an invalid PNG")
	}
	return output, nil
}

type swiftUIWorkerOutput struct {
	buffer bytes.Buffer
}

func (output *swiftUIWorkerOutput) Write(p []byte) (int, error) {
	if len(p) > swiftUIOutputLimit-output.buffer.Len() {
		return 0, io.ErrShortWrite
	}
	return output.buffer.Write(p)
}

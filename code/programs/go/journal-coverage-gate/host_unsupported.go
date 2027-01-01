//go:build !linux

package main

import (
	"context"
	"io"
)

type NativeRootedFixtureFSOpener struct{}

func (NativeRootedFixtureFSOpener) OpenRoot(string, []string) (RootedFixtureFS, error) {
	return nil, ErrUnsupportedHost
}

type NativeCommandRunner struct{}

func (NativeCommandRunner) Run(context.Context, CommandSpec) CommandResult {
	return CommandResult{ExitCode: -1, StartErr: ErrUnsupportedHost}
}

type NativeExportDataOpener struct{}

func (NativeExportDataOpener) OpenExport(string) (io.ReadCloser, error) {
	return nil, ErrUnsupportedHost
}

type nativeArtifactRunFactory struct{}

func (nativeArtifactRunFactory) OpenParentRoot(string) (ArtifactParentRoot, error) {
	return nil, ErrUnsupportedHost
}

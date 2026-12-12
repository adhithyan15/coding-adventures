package main

import "io"

// nativeOutputProduct is a borrowed, bounded byte view, not filesystem
// authority. Name is an opaque identifier; only the selected native transport
// adapter interprets its own fixed ordinal filenames. A sink consumes Reader
// synchronously and must not retain it after Deliver returns.
type nativeOutputProduct struct {
	Name   string
	Size   int64
	SHA256 string
	Reader io.Reader
}

// nativeOutputSink is the consumer's entire delivery requirement. No directory,
// native descriptor, CAS backend, environment or service locator crosses this
// boundary. The application explicitly selects a binding; nil means delivery
// was not requested, not permission to construct a default native backend.
//
// This is a manual injected bridge under KILN08. The capability manifest names
// the native adapter's effects; manifest-to-interface generation is not yet
// implemented for this bridge, and the interface alone is not a sandbox.
type nativeOutputSink interface {
	Deliver(products []nativeOutputProduct) error
}

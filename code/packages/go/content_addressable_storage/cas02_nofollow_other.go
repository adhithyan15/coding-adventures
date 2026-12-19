//go:build !unix

package content_addressable_storage

import "os"

// openObjectFile falls back to a plain open where the platform has no
// O_NOFOLLOW. Documented delta: on these platforms symlink refusal rests
// on the pre-open Lstat check, the facade re-hash, and the deployment
// requirement that store-root writes stay owner-only.
func openObjectFile(path string) (*os.File, error) {
	return os.Open(path)
}

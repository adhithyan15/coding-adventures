//go:build !unix

package content_addressable_storage

func makeFifo(_ string) error {
	return errNoFifo
}

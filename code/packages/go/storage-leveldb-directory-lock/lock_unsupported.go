//go:build !linux

package storageleveldbdirectorylock

import "os"

func acquirePlatformWithReceipt(*os.Root) (Lease, AcquisitionReceipt, error) {
	return Lease{}, AcquisitionReceipt{}, ErrUnsupported
}

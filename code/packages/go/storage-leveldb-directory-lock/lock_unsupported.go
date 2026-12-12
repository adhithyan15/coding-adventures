//go:build !linux

package storageleveldbdirectorylock

import "os"

func acquirePlatform(*os.Root) (Lease, error) { return Lease{}, ErrUnsupported }

package storageleveldbmanifestlinuxreopen

import storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"

func standardLimits() storageleveldbheldversionrecovery.Limits {
	return storageleveldbheldversionrecovery.Limits{MaxRecordBytes: 4096, MaxEntries: 128, MaxFieldBytes: 4096}
}

//go:build windows

package typeexports

import (
	"syscall"
	"unsafe"
)

var (
	advapi32                  = syscall.NewLazyDLL("advapi32.dll")
	getNamedSecurityInfoW     = advapi32.NewProc("GetNamedSecurityInfoW")
	getSecurityDescriptorDACL = advapi32.NewProc("GetSecurityDescriptorDacl")
	getACLInformation         = advapi32.NewProc("GetAclInformation")
	getACE                    = advapi32.NewProc("GetAce")
)

const (
	seFileObject                = 1
	ownerSecurityInformation    = 1
	daclSecurityInformation     = 4
	aclInfoClassSize            = 2
	accessAllowedACEType        = 0
	accessDeniedACEType         = 1
	systemAuditACEType          = 2
	systemAlarmACEType          = 3
	accessAllowedObjectACEType  = 5
	accessDeniedObjectACEType   = 6
	accessAllowedCallbackType   = 9
	accessDeniedCallbackType    = 10
	accessAllowedCallbackObject = 11
	accessDeniedCallbackObject  = 12
	systemMandatoryLabelACEType = 17
	systemResourceAttributeACE  = 18
	systemScopedPolicyACEType   = 19
	systemProcessTrustACEType   = 20
	systemAccessFilterACEType   = 21
)

type aclSizeInformation struct {
	AceCount      uint32
	AclBytesInUse uint32
	AclBytesFree  uint32
}

type aceHeader struct {
	Type  byte
	Flags byte
	Size  uint16
}

// windowsPrivateParent accepts only a DACL whose allow ACEs are limited to the
// directory owner, LocalSystem, or builtin administrators. The newly-created
// bundle inherits this ACL. Unknown/object/callback ACE forms fail closed.
func windowsPrivateParent(path string) bool {
	name, err := syscall.UTF16PtrFromString(path)
	if err != nil {
		return false
	}
	var owner, group, dacl, sacl, descriptor uintptr
	result, _, _ := getNamedSecurityInfoW.Call(
		uintptr(unsafe.Pointer(name)), seFileObject,
		ownerSecurityInformation|daclSecurityInformation,
		uintptr(unsafe.Pointer(&owner)), uintptr(unsafe.Pointer(&group)),
		uintptr(unsafe.Pointer(&dacl)), uintptr(unsafe.Pointer(&sacl)),
		uintptr(unsafe.Pointer(&descriptor)),
	)
	if result != 0 || descriptor == 0 || owner == 0 {
		return false
	}
	defer syscall.LocalFree(syscall.Handle(descriptor))
	var present, defaulted uint32
	result, _, _ = getSecurityDescriptorDACL.Call(descriptor, uintptr(unsafe.Pointer(&present)), uintptr(unsafe.Pointer(&dacl)), uintptr(unsafe.Pointer(&defaulted)))
	if result == 0 || present == 0 || dacl == 0 {
		return false
	}
	var info aclSizeInformation
	result, _, _ = getACLInformation.Call(dacl, uintptr(unsafe.Pointer(&info)), unsafe.Sizeof(info), aclInfoClassSize)
	if result == 0 || info.AceCount > 4096 {
		return false
	}
	ownerSID := (*syscall.SID)(unsafe.Pointer(owner))
	ownerString, err := ownerSID.String()
	if err != nil {
		return false
	}
	for index := uint32(0); index < info.AceCount; index++ {
		var address uintptr
		result, _, _ = getACE.Call(dacl, uintptr(index), uintptr(unsafe.Pointer(&address)))
		if result == 0 || address == 0 {
			return false
		}
		header := (*aceHeader)(unsafe.Pointer(address))
		if header.Size < 8 {
			return false
		}
		switch header.Type {
		case accessDeniedACEType, systemAuditACEType, systemAlarmACEType, systemMandatoryLabelACEType, systemResourceAttributeACE, systemScopedPolicyACEType, systemProcessTrustACEType, systemAccessFilterACEType:
			continue
		case accessAllowedACEType:
		case accessAllowedObjectACEType, accessDeniedObjectACEType, accessAllowedCallbackType, accessDeniedCallbackType, accessAllowedCallbackObject, accessDeniedCallbackObject:
			return false
		default:
			return false
		}
		sid := (*syscall.SID)(unsafe.Pointer(address + 8))
		sidString, err := sid.String()
		if err != nil {
			return false
		}
		if sidString != ownerString && sidString != "S-1-5-18" && sidString != "S-1-5-32-544" {
			return false
		}
	}
	return true
}

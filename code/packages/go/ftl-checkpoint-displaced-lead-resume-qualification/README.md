# FTL warm displaced-lead resume qualification

`QualifyWarm` qualifies one further erase cut against the exact immutable
`ftlnandrelocation.Device` returned by an earlier `AfterPrefix` erase. It uses
one detached media capture, mounts the committed version-two successor, checks
the selected durable owners and metadata/retirement fences, and confirms the
retained page-map roles still make the incomplete lead eraseable. It performs
no write or erase itself.

```go
qualification, err := ftlcheckpointdisplacedleadresumequalification.QualifyWarm(
    device, metadata, ledger, profile, bankA, bankB,
)
_ = qualification
_ = err
```

Keep the device and inputs stable through the call. The scalar result is
qualified only for this device value. A later adapter must qualify its own
input and make exactly one lower `Device.EraseBlock` call. Call E234/E235 for
the first erase; this package admits only a warm retry after an incomplete
prefix.

A completed erase with one incremented wear count returns E234's
`ErrLeadAlreadyErased`, including an `AfterMedia` lost acknowledgement. Cold
reconstruction and inference of erased `Stale` page roles require a separate
provenance proof and are intentionally outside this package.

Run `python3 tools/check_mutations.py` from this directory for the isolated
named source controls.

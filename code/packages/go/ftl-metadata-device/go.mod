module github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-device

go 1.26

require github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence v0.0.0

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-budget v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-victim v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-fences v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-retirement-controller v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-set v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-sequence v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-read-faults v0.0.0 // indirect
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-selector v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-evacuation-plan v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-terminal-owner v0.0.0
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence => ../ftl-erase-role-evidence

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement => ../ftl-allocation-retirement

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-fences => ../ftl-metadata-fences

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout => ../ftl-metadata-layout

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation => ../ftl-nand-relocation

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-victim => ../ftl-erase-victim

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-evacuation-plan => ../ftl-evacuation-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map => ../ftl-page-map

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts => ../nand-block-erase-cuts

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts => ../nand-page-program-cuts

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-budget => ../ftl-erase-budget

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-factory-bad-blocks => ../nand-factory-bad-blocks

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-retirement-controller => ../ftl-retirement-controller

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-read-faults => ../ftl-read-faults

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults => ../nand-in-service-read-faults

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record => ../ftl-mapping-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page => ../ftl-mapping-record-page

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader => ../ftl-metadata-slot-reader

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot => ../ftl-metadata-record-slot

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record => ../ftl-erase-intent-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader => ../ftl-metadata-record-reader

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-selector => ../ftl-erase-intent-selector

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent => ../ftl-protected-erase-intent

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-set => ../ftl-erase-intent-set

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order => ../ftl-metadata-replay-order

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-sequence => ../ftl-mapping-replay-sequence

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners => ../ftl-mapping-replay-owners

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-terminal-owner => ../ftl-terminal-owner

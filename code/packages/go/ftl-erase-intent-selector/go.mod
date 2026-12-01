module github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-selector

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-set v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-evacuation-plan v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader v0.0.0 // indirect
)

replace (
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record => ../ftl-erase-intent-record
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-set => ../ftl-erase-intent-set
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence => ../ftl-erase-role-evidence
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-evacuation-plan => ../ftl-evacuation-plan
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record => ../ftl-mapping-record
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page => ../ftl-mapping-record-page
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader => ../ftl-metadata-record-reader
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot => ../ftl-metadata-record-slot
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order => ../ftl-metadata-replay-order
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader => ../ftl-metadata-slot-reader
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation => ../ftl-nand-relocation
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map => ../ftl-page-map
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent => ../ftl-protected-erase-intent
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts => ../nand-block-erase-cuts
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults => ../nand-in-service-read-faults
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts => ../nand-page-program-cuts
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-victim => ../ftl-erase-victim

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-sequence => ../ftl-mapping-replay-sequence

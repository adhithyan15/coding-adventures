module github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority => ../ftl-checkpoint-bank-authority

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page => ../ftl-mapping-record-page

replace github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record => ../ftl-mapping-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts => ../nand-page-program-cuts

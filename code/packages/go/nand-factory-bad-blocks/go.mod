module github.com/adhithyan15/coding-adventures/code/packages/go/nand-factory-bad-blocks

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-read-fault-schedule v0.0.0
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash => ../nand-flash

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-read-fault-schedule => ../nand-read-fault-schedule

module github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-history

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-erase v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-page-program v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-page-read v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-byte v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-program v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-string v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/transistors v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-erase => ../nand-cell-block-erase

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-page-program => ../nand-cell-block-page-program

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-page-read => ../nand-cell-block-page-read

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash => ../nand-flash

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-byte => ../nand-word-line-byte

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-program => ../nand-word-line-program

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell => ../nand-slc-cell

replace github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-string => ../nand-slc-string

replace github.com/adhithyan15/coding-adventures/code/packages/go/transistors => ../transistors

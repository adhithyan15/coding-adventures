module github.com/adhithyan15/coding-adventures/code/packages/go/hash-map-variants-bench

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/concurrent-hash-map v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/concurrent-hash-map-variants v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hash-map v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/open-addressing-hash-map v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/separate-chaining-hash-map v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/hash-functions v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/hash-map => ../hash-map

replace github.com/adhithyan15/coding-adventures/code/packages/go/separate-chaining-hash-map => ../separate-chaining-hash-map

replace github.com/adhithyan15/coding-adventures/code/packages/go/open-addressing-hash-map => ../open-addressing-hash-map

replace github.com/adhithyan15/coding-adventures/code/packages/go/hash-functions => ../hash-functions

replace github.com/adhithyan15/coding-adventures/code/packages/go/concurrent-hash-map => ../concurrent-hash-map

replace github.com/adhithyan15/coding-adventures/code/packages/go/concurrent-hash-map-variants => ../concurrent-hash-map-variants

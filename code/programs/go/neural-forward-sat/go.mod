module github.com/adhithyan15/coding-adventures/code/programs/go/neural-forward-sat

go 1.26

toolchain go1.26.1

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/neural-graph-vm v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/neural-network v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/sat-solver v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/multi-directed-graph v0.0.0 // indirect

replace (
	github.com/adhithyan15/coding-adventures/code/packages/go/multi-directed-graph => ../../../packages/go/multi-directed-graph
	github.com/adhithyan15/coding-adventures/code/packages/go/neural-graph-vm => ../../../packages/go/neural-graph-vm
	github.com/adhithyan15/coding-adventures/code/packages/go/neural-network => ../../../packages/go/neural-network
	github.com/adhithyan15/coding-adventures/code/packages/go/sat-solver => ../../../packages/go/sat-solver
)

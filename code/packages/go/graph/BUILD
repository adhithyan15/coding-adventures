go vet ./...
go test -race ./... -v -cover
go build ./...
go test -run=^$ -fuzz=FuzzShortestPathWeightPreconditions -fuzztime=120000x -parallel=1 .
go test -run=^$ -fuzz=FuzzConcurrentGraphModelHistories -fuzztime=10000x -parallel=1 .
go test -run=^$ -fuzz=FuzzEdgeIdentityModel -fuzztime=30000x -parallel=1 .
go test -run=^$ -fuzz=FuzzShortestPathDistanceOverflow -fuzztime=120000x -parallel=1 .
go test -run=^$ -fuzz=FuzzCheckedEdgeMutationClasses -fuzztime=120000x -parallel=1 .
go test -run=^$ -fuzz=FuzzMinimumSpanningForest -fuzztime=300x -parallel=1 .
go test -run=^$ -fuzz=FuzzBridgesDeletionOracle -fuzztime=30000x -parallel=1 .
go test -run=^$ -fuzz=FuzzEdgesCanonicalParity -fuzztime=30000x -parallel=1 .
go test -run=^$ -fuzz=FuzzEdgesNonfiniteParity -fuzztime=30000x -parallel=1 .
go test -run=^$ -fuzz=FuzzEulerianTrailRawEdgeModel -fuzztime=3000x -parallel=1 .
go test -run=^$ -fuzz=FuzzHasCycleRawDSU -fuzztime=3000x -parallel=1 .
go test -run=^$ -fuzz=FuzzMinimumSpanningTreeFiniteSubsetOracle -fuzztime=3000x -parallel=1 .
go test -run=^$ -fuzz=FuzzGraphReprConstructors -fuzztime=3000x -parallel=1 .

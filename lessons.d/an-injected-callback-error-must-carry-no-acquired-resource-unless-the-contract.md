# An injected callback error must carry no acquired resource unless the contract says so

When a private lifecycle seam promises a usable resource only with nil error,
test fakes must honor that same result shape. Returning a resource with an
error can accidentally test a path the production callback cannot produce,
and can hide whether cleanup authority was correctly admitted. Model each
error result as nil resource plus the exact error; reserve contradictory
pairs for a separately named invalid-collaborator test only when the API
defines recovery for that pair.

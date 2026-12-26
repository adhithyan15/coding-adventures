# kiln-plugin

The boundary between Kiln's core and a language pack
([KILN22](../../../specs/KILN22-leaf-package-pilot.md) section 3, the smallest
slice of [KILN17](../../../specs/KILN17-plugin-pipeline.md)'s plugin API).

## Where it sits

```
kiln (core)  --->  kiln-plugin  <---  code/kiln/plugins/<name> (a pack)
```

The core knows paths, bytes, argv, environment pairs and digests. A pack knows
a language. Neither imports the other; the program that assembles Kiln imports
both.

## Usage

```go
type myPack struct{}

func (myPack) Describe() kilnplugin.Description {
    return kilnplugin.Description{Name: "my", Version: "1", Rules: []string{"my-test"}}
}
// Claim, Expand and Judge complete the Pack interface.
```

A pack is pure: every method gets its input as values. It never opens a file or
starts a process. It describes what to run as `Action` values, and reads results
back in `Judge`. A `Judge` that cannot parse an output must fail it.

## What the owner file adds to an action

The core copies two things from a package's owner file onto each action before
it is judged: `RetiredTests`, and `Floors`, the evidence floors the file raises
(KILN22 section 10.6). Neither can loosen a judge: a retired name is only
accepted, and a judge takes the higher of its own floor and the file's.

## Comparing with the older build

A pack may also implement `Comparer`: the environment that makes a package's
`BUILD` test runner write its report to files, and the reader of those files.
`kiln pilot gate` uses it to compare Kiln with the `BUILD` (KILN22 section 9).
`Description` also names the pack's test files and the repository paths that
are part of the judge, which the gate serves from the base commit. A pack that
implements `LocalDependent` names the directories a manifest depends on, so the
gate can hold the test tooling to those paths.

## Not built

The other KILN17 hooks (`gate`, `cutoff`, `export`, `render`, `extend`), the
memo and the CAS are not part of this slice.

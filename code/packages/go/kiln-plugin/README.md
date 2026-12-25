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

## Not built

The other KILN17 hooks (`gate`, `cutoff`, `export`, `render`, `extend`), the
memo and the CAS are not part of this slice.

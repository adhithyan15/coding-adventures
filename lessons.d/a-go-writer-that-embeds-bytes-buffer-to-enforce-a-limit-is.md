---
category: Security boundaries
---

# A Go writer that embeds bytes.Buffer to enforce a limit is bypassed by io.Copy through ReadFrom

The build tool's git Runner (`internal/gitrunner`, issue #21781) first
bounded git's output with

```go
type boundedBuffer struct {
	bytes.Buffer // embedded
	limit int
	over  bool
}
func (b *boundedBuffer) Write(p []byte) (int, error) { /* refuse past limit */ }
```

and set it as `exec.Cmd.Stdout`. The limit never fired. `os/exec` copies
the pipe with `io.Copy`, and `io.Copy` prefers the destination's
`ReadFrom` over `Write`. Embedding `bytes.Buffer` promotes its `ReadFrom`,
so the whole stream went straight into the buffer: an unbounded read, and
a "limit" that a hostile repository could have flooded past. The stderr
"keep the first 512 bytes" buffer had the same hole.

The fix is to hold the buffer in a named field (`buf bytes.Buffer`) so the
only method the type has is your own `Write`. The same trap applies to any
type that embeds `*os.File`, `bufio.Writer` or anything else implementing
`io.ReaderFrom`, and on the read side to embedding something with `WriteTo`.

A second trap in the same code: a writer that keeps only a prefix must
still report `len(p)` as written. Returning the shorter count makes
`io.Copy` stop with `io.ErrShortWrite`, which closes the pipe, and the
child dies of SIGPIPE before it can report its own exit status.

What caught both: contract tests with real processes (`printf` past the
limit must fail; 5000 bytes of stderr must be cut to 512; a 200 KB stderr
writer must still reach its own `exit 4`). A unit test that calls `Write`
directly passes either way, so test limits through the real copy path.

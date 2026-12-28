package starlarkinterpreter

import (
	"fmt"
	"testing"
)

// A symbol the module does not define must not become None (issue #24128).
func TestMissingLoadSymbolIsAnError(t *testing.T) {
	files := DictResolver(map[string]string{"m": "v = 1\n_p = 2\n"})
	for _, source := range []string{"load(\"m\", \"nope\")\n", "load(\"m\", \"_p\")\n"} {
		err := func() (err error) {
			defer func() {
				if r := recover(); r != nil {
					err = fmt.Errorf("panic: %v", r)
				}
			}()
			_, err = Interpret(source, files)
			return err
		}()
		if err == nil {
			t.Errorf("%q: no error", source)
		}
	}
}

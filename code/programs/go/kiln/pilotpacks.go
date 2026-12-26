// The assembly point: the one core file that imports a language pack, and so
// the only one the core string check exempts (KILN22 section 3.1).  Packs are
// compiled in and listed here; there is no registry.
package main

import (
	"github.com/adhithyan15/coding-adventures/code/kiln/plugins/npm"
	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

func pilotPacks() []kp.Pack { return []kp.Pack{npm.New()} }

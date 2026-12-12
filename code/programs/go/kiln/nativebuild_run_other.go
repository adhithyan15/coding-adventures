//go:build !linux || !amd64

package main

import (
	"fmt"
	"io"
)

func runNativeBuild(_ []string, _ io.Writer, stderr io.Writer) int {
	fmt.Fprintln(stderr, "kiln: SANDBOX")
	return 1
}

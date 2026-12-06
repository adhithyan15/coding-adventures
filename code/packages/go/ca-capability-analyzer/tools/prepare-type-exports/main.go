package main

import (
	"flag"
	"fmt"
	"io"
	"os"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/packages/go/ca-capability-analyzer/tools/typeexports"
)

func main() {
	os.Exit(run(os.Args[1:], os.Stdout, os.Stderr))
}

func run(args []string, stdout, stderr io.Writer) int {
	flags := flag.NewFlagSet("prepare-type-exports", flag.ContinueOnError)
	flags.SetOutput(stderr)
	dir := flags.String("dir", ".", "target Go package directory")
	out := flags.String("out", "", "fresh private output directory")
	goTool := flags.String("go", "", "absolute pinned Go executable")
	tags := flags.String("tags", "", "comma-separated build tags")
	if err := flags.Parse(args); err != nil {
		if err == flag.ErrHelp {
			return 0
		}
		return 2
	}
	var buildTags []string
	for _, tag := range strings.Split(*tags, ",") {
		if tag != "" {
			buildTags = append(buildTags, tag)
		}
	}
	if err := typeexports.Prepare(*dir, *out, *goTool, buildTags); err != nil {
		fmt.Fprintln(stderr, "prepare-type-exports:", err)
		return 1
	}
	fmt.Fprintf(stdout, "prepared standard-library exports for %s\n", *dir)
	return 0
}

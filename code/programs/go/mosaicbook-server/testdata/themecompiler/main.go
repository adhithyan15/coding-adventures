package main

import (
	"flag"
	"fmt"
	"image"
	"image/png"
	"os"
	"path/filepath"
)

func main() {
	style := flag.String("style", "", "")
	backend := flag.String("backend", "", "")
	output := flag.String("output", "", "")
	flag.String("interface", "", "")
	flag.String("layout", "", "")
	flag.Bool("strict-fixtures", false, "")
	flag.Parse()

	data, err := os.ReadFile(*style)
	if err != nil {
		fail(err)
	}
	if string(data) == "broken stylesheet" {
		fail(fmt.Errorf("broken stylesheet"))
	}
	if *backend != "paint" {
		if err := os.WriteFile(*output, []byte(filepath.Base(*style)), 0o600); err != nil {
			fail(err)
		}
		return
	}
	file, err := os.Create(*output)
	if err != nil {
		fail(err)
	}
	if err := png.Encode(file, image.NewRGBA(image.Rect(0, 0, 1, 1))); err != nil {
		fail(err)
	}
	if err := file.Close(); err != nil {
		fail(err)
	}
}

func fail(err error) {
	fmt.Fprintln(os.Stderr, err)
	os.Exit(1)
}

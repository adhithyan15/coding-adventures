# Makefile for compiling the Zenodo v1 technical report PDF (`out/` is used,
# never `build/`, per repo case-insensitive filesystem rules).

PDF := warrant-constraint-vm-tr-v1.pdf

.PHONY: all clean

all: $(PDF)

$(PDF): main.tex references.bib
	mkdir -p out
	latexmk -pdf -interaction=nonstopmode -halt-on-error -outdir=out main.tex
	cp out/main.pdf $(PDF)

clean:
	rm -rf out $(PDF)

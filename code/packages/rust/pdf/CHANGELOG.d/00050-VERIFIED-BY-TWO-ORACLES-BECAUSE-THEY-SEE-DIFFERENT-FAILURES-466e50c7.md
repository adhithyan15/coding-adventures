### Verified by two oracles, because they see different failures

`pdftotext` exercises the `/ToUnicode` CMap, which is **invisible to
rendering**: a PDF without one draws perfectly and yields gibberish when
selected, searched or read aloud. `pdftoppm` exercises the glyphs, since a
correct CMap over a broken font extracts perfect text from a blank page.

Both run against Latin, Tamil and Japanese — the scripts that force embedding
in the first place, so a pipeline checked only on Latin is checked on the half
that already worked.

Mutation-checked: dropping `/ToUnicode` makes Tamil extract as `\u{6}\u{7}`,
its raw glyph ids, while the page still renders perfectly.


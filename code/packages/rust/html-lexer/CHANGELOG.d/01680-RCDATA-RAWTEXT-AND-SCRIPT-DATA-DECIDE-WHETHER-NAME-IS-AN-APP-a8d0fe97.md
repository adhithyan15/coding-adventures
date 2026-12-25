- RCDATA, RAWTEXT and script data decide whether `</name` is an appropriate
  end tag at the first whitespace or `/`, as the WHATWG tokenizer does, instead
  of only at `>`. So `<script></script ` followed by end of file drops the
  unfinished tag with `eof-in-tag` (it used to become text), `</script/ >`
  closes the script, and `</scrip ` inside `<!--` is text at once, so a later
  `</script>` still closes. New `*_end_tag_mismatch` and
  `*_self_closing_end_tag_mismatch` states turn a mismatched name back into
  text; a mismatched tag seeded through `HtmlLexContext::end_tag_continuation`
  keeps its literal recovery. `html-tree-builder` passes 31 more corpus cases.

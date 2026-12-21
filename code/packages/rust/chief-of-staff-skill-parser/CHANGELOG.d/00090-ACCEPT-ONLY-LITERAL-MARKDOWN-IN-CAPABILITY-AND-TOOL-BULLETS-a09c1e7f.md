- Accept only LITERAL Markdown in capability and tool bullets and in the section
  headings that introduce them. `inline_text` resolves an image to its alt text,
  drops raw inline HTML while keeping the text around it, and concatenates with
  no separator, so a bullet could authorize a tool that the rendered document
  never shows: `- ![&#97;dmin&#46;exec&#95;all](pixel.png)` yielded
  `admin.exec_all`, absent from the source bytes and rendered as a picture. Only
  `Text` and `CodeSpan` are accepted now.

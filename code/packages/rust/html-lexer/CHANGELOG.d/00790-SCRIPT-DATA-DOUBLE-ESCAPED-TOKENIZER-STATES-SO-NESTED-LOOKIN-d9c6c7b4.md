- Script-data double-escaped tokenizer states, so nested-looking
  `<script>...</script>` text inside escaped script comments does not
  prematurely emit the outer script end tag.

## Text and Heading (UI97 brick 4)

- `Kit::text` and `Kit::heading`, with the `Text` and `Heading` props. Every
  `Kit` must now implement both.
- `shown_from_host` cleans bound text as `name_from_host` does, through
  `mosaic-text-ingest`, with a cap of 4,096 characters.

### VER35aq local source map byte correspondence

- Add a pure bounded receiver for fixed local source-map contexts, independently comparing original SHA256/length and pinned UTF-8 BOM/CRLF normalization against caller-admitted bytes.
- Require canonical closed JSON and complete distinct accounting of every local/imported/virtual snapshot slot. Preserve imported/virtual records as unprojected; return frozen metadata-only diagnostics.
- Matching data authenticates no compiler, loader, module/import/dependency closure, output, effect or approval. Native production/installed composition and full source binding remain separate; F13 stays unavailable.

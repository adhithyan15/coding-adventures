# Preserve old manifests when all temporary names are occupied

Add regression coverage proving that exhausting the bounded atomic temporary filename attempts returns an I/O error without replacing the existing manifest.

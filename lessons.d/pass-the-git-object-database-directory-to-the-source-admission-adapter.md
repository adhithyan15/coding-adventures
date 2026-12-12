---
category: Supply chain & CI pinning
---

# Pass the Git object database directory to the source admission adapter

The first VER35ai live composition passed the checkout root to GitObjects.
That adapter deliberately invokes Git with an explicit --git-dir; it expects
the actual object database directory, not a worktree discovery location. Git
closed its batch stream and admission refused before compiler work. Use the
trusted common Git directory (the main checkout's .git here), verify the
selected revision through admission, and retain the explicit directory in
local invocation context. Do not weaken transport checks or infer a different
revision to turn a configuration error into success.

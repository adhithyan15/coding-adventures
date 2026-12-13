### Fixed Pages deploys by retiring Language Ladder

- GitHub Pages deploys were timing out because `gh-pages` had grown to about 8 GB: `deploy-language-ladder.yml` used `keep_files: true`, and each build left behind another 13 MB hashed `lesson-sources-*.js` (1,271 copies), pushing the Pages artifact to 1.49 GB against the 1 GB limit.
- Language Ladder is deprecated; the curriculum is published as the human-language books. Removed `deploy-language-ladder.yml`, added the idempotent one-shot `retire-language-ladder.yml` that deletes `language-ladder/` from `gh-pages`, and removed the app's links from the root README, the landing page, and the products site's preserved routes.
- Recorded the failure in `lessons.d/`.

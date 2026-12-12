### Give the repo-wide metadata contracts job a 40-minute timeout

- `.github/workflows/ci.yml`: the "Repo-wide metadata contracts" job now has `timeout-minutes: 40` instead of 30. A full run takes 21-26 minutes, so on #21088 a slow runner hit the 30-minute limit partway through "Verify capability cage contracts". The CI gate failed even though no test had failed. No step changes.

"""Workflow fixtures shared by the tests.  Plain text: the library opens nothing."""

import functools

from coding_adventures_github_actions_simulator import load_workflow

# For tests of the loader's and encoder's own rules, on workflows that are not
# one of the canonical pipelines.  `test_job_shapes.py` covers those.
load_any = functools.partial(load_workflow, shapes=None)

DIST = "code/programs/typescript/app/dist"
CHECK_STEP = """      - name: Check
        run: |
          cd code/programs/typescript/app
          node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist
"""

GOOD = """
name: Good
on:
  push:
    branches: [main]
    paths: ["app/**", "lib/*.ts"]
permissions:
  contents: read
concurrency:
  group: app-pages
  cancel-in-progress: false
  queue: max
jobs:
  build:
    runs-on: ubuntu-latest
    timeout-minutes: 60
    steps:
      - uses: actions/checkout@v7
      - name: Install
        run: npm ci
      - name: Build
        id: build
        run: (cd code/programs/typescript/app && npm run build)
      - name: Check
        run: |
          cd code/programs/typescript/app
          node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist
      - uses: actions/upload-artifact@v7
        with:
          name: site
          path: code/programs/typescript/app/dist
          if-no-files-found: error
          retention-days: 1
  publish:
    needs: build
    runs-on: ubuntu-latest
    timeout-minutes: 10
    permissions:
      contents: write
    steps:
      - uses: actions/download-artifact@v8
        with:
          name: site
          path: site
      - uses: actions/checkout@v7
        with:
          persist-credentials: false
          sparse-checkout: code/scripts
      - env:
          GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}
        run: >-
          python3 code/scripts/deploy_gh_pages.py
          --publish-dir site --destination-dir app
"""

# Everything wrong at once, so that each invariant has something to catch.
BAD = """
name: Bad
on:
  push:
    branches: [main]
  workflow_dispatch:
permissions:
  contents: write
concurrency:
  group: gh-pages-deployment
  queue: max
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      # Only the publisher's checkout: a full one would be unreadable, since any
      # other checkout in a publishing job could overwrite the publisher.
      - uses: actions/checkout@v7
        with:
          persist-credentials: false
          sparse-checkout: code/scripts
      - name: Build
        continue-on-error: true
        run: (cd code/programs/typescript/app && npm run build)
      - uses: actions/upload-artifact@v7
        with:
          name: site
          path: code/programs/typescript/app/dist
      - env:
          GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}
        run: >-
          python3 code/scripts/deploy_gh_pages.py
          --publish-dir code/programs/typescript/app/dist --destination-dir app
"""

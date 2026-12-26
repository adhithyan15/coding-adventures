- Security: the generated Pages workflow no longer uses
  `peaceiris/actions-gh-pages`. A `contents: read` job builds, without persisting
  credentials, and uploads the site. The only `contents: write` job checks nothing
  out, runs no npm, and pushes with plain `git`, passing the token as a header.
  It joins the `gh-pages-deployment` concurrency group, and refuses symbolic links
  and an empty site. Hooks are off, ignore and attribute files in the site
  neither drop nor rewrite anything, nested `.git` directories are removed, and
  a failed push is checked against the server before it is reported.

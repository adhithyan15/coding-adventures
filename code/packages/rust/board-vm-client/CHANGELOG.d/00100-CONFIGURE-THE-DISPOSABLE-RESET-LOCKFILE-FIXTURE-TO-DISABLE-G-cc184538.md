- Configure the disposable RESET lockfile fixture to disable Git auto garbage
  collection and maintenance in its local repository config before committing.
  The test still makes a real Git commit and keeps its byte-strict source and
  lock checks; no global Git config is changed.


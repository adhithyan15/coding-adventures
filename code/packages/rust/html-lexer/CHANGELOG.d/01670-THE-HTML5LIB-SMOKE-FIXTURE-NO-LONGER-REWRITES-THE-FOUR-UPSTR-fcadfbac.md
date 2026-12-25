- The html5lib smoke fixture no longer rewrites the four upstream "End tag
  closing RCDATA or RAWTEXT" cases to the old output:
  `normalize_html5lib_fixtures.py` keeps upstream's tokens and `eof-in-tag`.

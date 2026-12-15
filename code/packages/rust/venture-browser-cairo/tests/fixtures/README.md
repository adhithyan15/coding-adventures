# Historical CERN source fixture

`cern-theproject-2013.txt` is the 2,217-byte response body for the canonical
historical URL `http://info.cern.ch/hypertext/WWW/TheProject.html`, retrieved
from the Internet Archive capture at
`https://web.archive.org/web/20130427093205id_/http://info.cern.ch/hypertext/WWW/TheProject.html`.
The source bytes have SHA-256
`d78ac003f36a0ed898bcda19b10daaf5a928a250014fbb4a1daa823ef4e6b71b`.
The live CERN endpoint was not used by the capture command; this fixture keeps
the document input stable and avoids presenting an archival replay as a live
network response. The original page has no external images or stylesheets.

This is a pinned early Web document source, not a byte-for-byte reconstruction
of the original 1992 server response. The archived response itself identifies
its title and historical page content. Venture's capture is an incremental
browser baseline: its page and links render through Venture's own HTML-to-layout,
text shaping, paint, and Cairo host; it does not claim modern browser parity.

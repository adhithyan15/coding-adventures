- Added queue-full handling that defers and pauses the current TCP read, then
  resumes paused reads when worker responses release queue capacity.

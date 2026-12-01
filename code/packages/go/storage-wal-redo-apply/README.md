# storage-wal-redo-apply

Replays an admitted committed redo plan into data pages. It completes one full page write and its durability barrier before moving to the next image. A refusal while applying reports the current page, source record LSN, successful block prefix, and prior acknowledged image count; a lost barrier response may leave bytes durable while returning an interruption.

Run `sh BUILD` on Unix. `BUILD_windows` lists the direct Go commands for Windows.

`ApplyPlan` applies an already admitted ordered image plan. It opens the pager, preflights every record kind, page ID, and image width before any write, then shares Replay's page-write/barrier loop. Empty plans issue no writes or barriers. The caller holds the supplied plan and device view stable for the call.

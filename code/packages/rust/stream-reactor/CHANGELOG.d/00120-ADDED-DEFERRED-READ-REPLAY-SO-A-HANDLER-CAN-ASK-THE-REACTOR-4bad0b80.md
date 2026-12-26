- Added deferred-read replay so a handler can ask the reactor to retry an
  already-read byte chunk after reads are resumed.

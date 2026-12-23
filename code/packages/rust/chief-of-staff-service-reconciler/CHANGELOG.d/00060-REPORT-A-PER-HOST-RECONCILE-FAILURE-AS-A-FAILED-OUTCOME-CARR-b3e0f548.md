- Report a per-host reconcile failure as a `Failed` outcome carrying its reason,
  instead of raising it out of the walk. A per-host error used to abort the tick
  for every other host and, through the daemon's scheduler, stop the daemon --
  which a supervised host could trigger on demand, and which reset every
  restart budget when the daemon came back.

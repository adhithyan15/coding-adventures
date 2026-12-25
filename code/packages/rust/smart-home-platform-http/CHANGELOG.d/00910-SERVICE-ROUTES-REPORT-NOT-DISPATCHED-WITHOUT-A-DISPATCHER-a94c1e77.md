- Service routes now return `not_dispatched` and leave device state alone
  unless an application injects `with_command_dispatcher` (issue 22674). The
  dashboard shell no longer logs such a command as accepted.

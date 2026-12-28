"""Public adapter for the fixed comparison command."""


def run(argv, *, open_member, write_json, write_error):
    """Return a command status and emit a payload through the given boundary."""
    write_error("sensor-gap-bench: command unavailable\n")
    return 2

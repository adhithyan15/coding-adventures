"""A complete launch transaction with separately scoped injected services.

The scheduler returns a child blocked before work. Its real worker lease is
transferred to that child. Only after durable conditional launch publication may
the supervisor release the child. Failed publication aborts only its own blocked
child; an already-running healthy worker is never cancelled or replaced.
"""

from dataclasses import dataclass


@dataclass(frozen=True)
class LaunchSnapshot:
    value: dict | None
    version: str | None


def supervise(
    *,
    command,
    launch_decision,
    authorize_epoch,
    records,
    process_probe,
    run_lease,
    worker_lease,
    storage_probe,
    scheduler,
    log_sink,
):
    """Execute qualification -> locks -> blocked spawn -> durable CAS -> release.

    records is scoped to launch/failure/pipeline markers, not a general object
    container. log_sink grants append-only bytes for this attempt. The native
    POSIX implementation is selected by the application; no provider is discovered here.
    launch_decision is mandatory and owns qualification/process/storage policy;
    it is never replaced by a permissive library default. No model authority is minted.
    """
    epoch = authorize_epoch()
    with run_lease():
        snapshot = records.read_launch()
        if type(snapshot) is not LaunchSnapshot:
            raise ValueError("invalid conditional launch snapshot")
        failure, complete = records.failure_present(), records.pipeline_complete()
        # Inspect the exact existing process before attempting the shared lease;
        # its own healthy lease being busy must not hide already-running status.
        decision = launch_decision(
            epoch,
            command,
            snapshot.value,
            process_probe,
            failure_exists=failure,
            training_complete=complete,
            free_bytes=0,
            shared_worker_available=False,
        )
        if decision != "queued_worker_busy":
            return {
                "status": decision,
                "qualification_sha256": epoch.qualification_sha256,
            }
        try:
            lease = worker_lease()
        except BlockingIOError:
            return {
                "status": "queued_worker_busy",
                "qualification_sha256": epoch.qualification_sha256,
            }
        with lease:
            decision = launch_decision(
                epoch,
                command,
                snapshot.value,
                process_probe,
                failure_exists=failure,
                training_complete=complete,
                free_bytes=storage_probe.free_bytes(),
                shared_worker_available=True,
            )
            if decision not in (
                "eligible_new",
                "eligible_resume_complete_checkpoint_only",
            ):
                return {"status": decision}
            launch_mode = "fresh" if decision == "eligible_new" else "resume"
            child = scheduler.spawn_blocked(
                command, lease, log_sink, epoch.qualification_sha256, launch_mode=launch_mode
            )
            released = False
            try:
                actual = child.identity()
                if actual.command != command or actual.state in ("Z", "X", "x"):
                    raise ValueError("new child identity differs before release")
                record = {
                    "pid": actual.pid,
                    "proc_start_ticks": actual.start_ticks,
                    "command": list(actual.command),
                    "qualification_sha256": epoch.qualification_sha256,
                    "launch_mode": launch_mode,
                }
                records.publish_launch(record, expected_version=snapshot.version)
                child.release()
                released = True
                return {
                    "status": "launched" if decision == "eligible_new" else "resumed",
                    **record,
                }
            finally:
                if not released:
                    child.abort_before_release()

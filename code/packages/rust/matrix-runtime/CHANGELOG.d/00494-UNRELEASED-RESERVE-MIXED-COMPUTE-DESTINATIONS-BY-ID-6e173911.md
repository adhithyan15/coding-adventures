## [Unreleased] — Reserve mixed compute destinations by ID

- Reserve one byte for mixed dispatch compute destinations until the packet installs their full tensor extent. Keep full reservations for upload targets, and retain the planned extent for admission.

- Handler errors carry `&'static str` messages with nothing interpolated, and
  `details` stays JSON `null`. The one value forwarded from a lower layer is
  `LeaseError::InvalidParameter`, whose payload is itself typed `&'static str`
  and so cannot carry runtime data by construction.

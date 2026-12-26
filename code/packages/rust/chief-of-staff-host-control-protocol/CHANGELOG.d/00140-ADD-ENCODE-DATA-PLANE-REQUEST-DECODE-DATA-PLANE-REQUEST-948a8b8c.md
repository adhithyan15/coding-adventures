- Add `encode_data_plane_request`, `decode_data_plane_request`,
  `encode_data_plane_response` and `decode_data_plane_response`: the
  bounded, total data-plane codec as `tag || body` (D18S P2.6d). The
  supervisor will relay checked requests to a per-agent broker in this form.

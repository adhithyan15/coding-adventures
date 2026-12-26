- **Security**: rotating or re-registering a secret now revokes every
  outstanding lease over the previous value. A lease holds its own copy of the
  payload taken at issue time, so overwriting the stored value alone left the
  old one redeemable for the remaining lifetime — meaning a secret rotated
  *because it was compromised* kept serving the compromised value. Tightening a
  policy had the same shape.

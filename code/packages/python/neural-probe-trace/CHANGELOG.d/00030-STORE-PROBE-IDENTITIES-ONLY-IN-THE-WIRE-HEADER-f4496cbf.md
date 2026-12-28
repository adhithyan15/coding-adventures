## Store probe identities only in the wire header

Keep run and probe-set identities in the canonical header. Append writes only
head and count, and reset writes the validated replacement identities.

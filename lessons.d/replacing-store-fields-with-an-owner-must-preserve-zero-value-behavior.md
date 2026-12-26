# Replacing Store fields with an owner must preserve zero-value behavior

Moving fields behind a private owner pointer changes the meaning of a zero
value unless each public method's old nil-receiver and uninitialized-field
results are audited separately. For example, the existing Store's zero value
returns ErrAttemptLimit from Begin and ErrUnknownID from Open/Remove, while a
nil `*Store` returns ErrNilBackend; Close is nil in both cases. Write those
observed results into the spec and preserve them without a global mutable
empty owner. Also check behavior after Close on the zero value.

category: Repo policy / workflow reminders

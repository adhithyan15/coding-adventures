### Refuse the profile clause (ADL-001a)

- ADL-001a (VER33 4.9): a `profile NAME` clause in a document header is refused by name (`UnsupportedProfile`, still W0001) instead of failing as a generic unexpected token; this compiler implements the v0 pure profile only. The syntax-corpus test now counts 61 cases and expects that refusal for the profile-header cases.

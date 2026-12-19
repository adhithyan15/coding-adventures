Corrected the README's opening paragraph, which still called the private
native request assertion owner "unwired" and said consumer integration
remained separate. Since #21728 the private, default-off request audit
consumer seals and retires assertions through it; every command and public
wrapper still leaves that audit off. Documentation only; no code changed.

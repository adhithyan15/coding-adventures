- **Security:** on Unix, refuse a trusted key file that another user can write,
  directly or through a directory above it, or that neither this user nor root
  owns (`KeyringLoadError::KeyFileInsecure`, #22132). A linked directory on the
  path is now refused too. Windows is unchanged.

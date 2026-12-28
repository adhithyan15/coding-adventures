- **Security:** on Unix, `load_config_file` refuses a config that another user
  can write, directly or through a directory above it, or that neither this
  user nor root owns (`ChiefDaemonError::ConfigFileInsecure`, #22132). A linked
  directory on the path is now refused too. Windows is unchanged.

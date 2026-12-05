# Unreleased — D184 observer-retirement test

- The WX-H generator test now allows the one D184 healthy-Windows-worker join
  only after the owned OS thread handle signals termination within the
  original cleanup budget. It still rejects joins outside that path and
  `JoinHandle::is_finished` as teardown evidence. This corrects a static test
  assertion; generated runtime code, observer limits, and fault behavior are
  unchanged. Native Windows TLS-destructor/full-stdout retirement tests remain
  required for current-head acceptance.

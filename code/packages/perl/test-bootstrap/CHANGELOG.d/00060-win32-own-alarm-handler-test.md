## [0.01] - Win32 alarm handler test

### Fixed

- The alarm-handler self-test now polls a bounded `Time::HiRes::time` deadline
  in ordinary Perl ops. This lets Strawberry Perl's Win32 message-window timer
  deliver its signal and still asserts that the target's handler actually ran.

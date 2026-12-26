- `SystemResolver` refuses an empty host name itself. Windows'
  `getaddrinfo` answered one with the machine's own addresses where glibc
  and macOS fail, so `the_system_resolver_answers_from_the_host_table`
  failed the first time this crate's tests ran on windows-2025.

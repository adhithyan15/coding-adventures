- The closure walker fails closed; destination claims narrowed.

  ### Fixed (tests and documents only)

  - The CWE-1104 walker counted brackets inside strings, so
    `description = "x ["` hid every line after it. Brackets and comments are now
    read outside strings only, and a manifest it cannot follow is a failure.
  - The CWE-918 note and NET05 claimed more than the host allow-list does.
    Numeric IPv4 forms and trailing dots pass it: an address policy belongs on
    resolved addresses.

  ### Added

  - A test that a panicking `WorkMeter` unwinds to the caller and leaves the
    client usable.

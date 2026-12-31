### Changed — keep font inspection tests within the build budget

Count every inspected character and record the first backward inspection
through both production callers. Assert the same ordering and work bounds
once per fixture.

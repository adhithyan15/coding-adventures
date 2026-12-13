# Observe zero-test execution instead of assuming its exit status

category: Testing & coverage

An NN59 negative controller expected unittest empty discovery to return zero,
but the selected interpreter returned status5 with NO TESTS RAN. Preserve that
setup observation separately. To exercise the actual zero-tests/exit0 boundary,
run a real empty TestSuite through TextTestRunner and intentionally ignore its
result in the test-only child. Observe the empty executed-ID set and reject it;
neither exit0 nor a framework-specific nonzero convention proves tests ran.

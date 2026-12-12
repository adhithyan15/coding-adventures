package historicalweb

import "testing"

func TestHWEB35InternalEmptyFieldNameIsNotAToken(t *testing.T) {
	if validHTTP10HeaderName(nil) || validHTTP10HeaderName([]byte{}) {
		t.Fatal("empty field name accepted as RFC token")
	}
	if !validHTTP10HeaderName([]byte("X-Test_1")) {
		t.Fatal("ordinary visible token bytes were rejected")
	}
}

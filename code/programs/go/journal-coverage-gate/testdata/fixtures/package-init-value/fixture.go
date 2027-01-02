package fixture

import marker "errors"

const packageMessage = "package initialized"

var (
    initCalls = initialCounter()
    initializedError = makeInitializationError(
        packageMessage,
    )
)

func initialCounter() int {
    return 0
}

func makeInitializationError(message string) error {
    initCalls++
    return marker.New(message)
}

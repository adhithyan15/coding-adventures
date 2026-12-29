Release temporary decode input views on success and failure
Callers can resize the input bytearray while retaining a caught validation error
and traceback. Decode releases its own temporary views before checking copied
slots. Callers retain ownership of any memoryview they supply.

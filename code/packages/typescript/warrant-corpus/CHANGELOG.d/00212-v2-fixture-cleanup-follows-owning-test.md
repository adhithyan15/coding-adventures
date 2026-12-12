# V2 fixture cleanup follows its owning test

Temporary directories created through the shared v2 test helper are now removed
when their individual test completes. This prevents completed concurrent tests
from retaining fixture trees until the entire test file finishes.

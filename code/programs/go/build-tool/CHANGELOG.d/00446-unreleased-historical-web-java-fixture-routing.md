# Route historical-web vectors to the Java package

The build-tool registry now selects `java/historical-web` when the shared
HWEB-00 vectors change. The exact vector path is also used for fallback package
hashing and Kiln `repo_inputs`; focused graph tests include its Java
test-bootstrap prerequisite.

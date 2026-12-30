### Fixed - mount browser preview components with story fixtures

Mount the generated custom element in MosaicBook's Web Component iframe and
supply the declared fixture attributes. In the React iframe, transpile generated
TSX and mount the named export with typed story props. The toolkit Button now
shows its fixture label and native disabled state in both backends.

# build-tool: deps=python/test-bootstrap
if [ "$(uname -s)" = "Darwin" ] && [ "$(uname -m)" = "arm64" ]; then (cd ../paint-vm-metal-native && bash BUILD) && (cd ../paint-codec-png-native && bash BUILD); fi
PYTHONPATH="src:../paint-instructions/src:../barcode-layout-1d/src:../pixel_container/src:../code39/src:../codabar/src:../code128/src:../ean-13/src:../itf/src:../upc-a/src:../paint-vm-metal-native/src:../paint-codec-png-native/src:../test-bootstrap/src" python3 tests/test_barcode_1d.py

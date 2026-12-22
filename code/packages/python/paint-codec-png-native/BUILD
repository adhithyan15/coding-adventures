# build-tool: deps=python/pixel_container
cargo build --release
if [ -f target/release/libpaint_codec_png_native.so ]; then cp target/release/libpaint_codec_png_native.so src/paint_codec_png_native/paint_codec_png_native.so; elif [ -f target/release/libpaint_codec_png_native.dylib ]; then cp target/release/libpaint_codec_png_native.dylib src/paint_codec_png_native/paint_codec_png_native.so; elif [ -f target/release/paint_codec_png_native.dll ]; then cp target/release/paint_codec_png_native.dll src/paint_codec_png_native/paint_codec_png_native.pyd; fi
PYTHONPATH="src:../test-bootstrap/src:../pixel_container/src" python3 tests/test_paint_codec_png_native.py

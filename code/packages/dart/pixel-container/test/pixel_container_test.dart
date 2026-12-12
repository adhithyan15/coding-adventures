import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_pixel_container/coding_adventures_pixel_container.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

final class StubCodec implements ImageCodec {
  @override
  String get mimeType => 'image/x-stub';

  @override
  Uint8List encode(PixelContainer pixels) =>
      Uint8List.fromList([pixels.width, pixels.height, ...pixels.data]);

  @override
  PixelContainer decode(Uint8List bytes) {
    if (bytes.length < 2) throw const FormatException('stub image too short');
    return PixelContainer.fromData(
      bytes[0],
      bytes[1],
      Uint8List.fromList(bytes.sublist(2)),
    );
  }
}

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('construction/allocates_transparent_bytes', (ctx) {
      final pixels = PixelContainer(4, 3);
      expect(pixels.width).toBe(4);
      expect(pixels.height).toBe(3);
      expect(pixels.pixelCount).toBe(12);
      expect(pixels.byteCount).toBe(48);
      expect(pixels.data.every((b) => b == 0)).toBeTruthy();
      return const Pass();
    })
    ..add('construction/supports_zero_dimensions', (ctx) {
      expect(PixelContainer(0, 0).data.isEmpty).toBeTruthy();
      expect(PixelContainer(0, 5).data.isEmpty).toBeTruthy();
      expect(PixelContainer(5, 0).data.isEmpty).toBeTruthy();
      return const Pass();
    })
    ..add('construction/rejects_negative_dimensions', (ctx) {
      _expectThrows<RangeError>(() => PixelContainer(-1, 1));
      _expectThrows<RangeError>(() => PixelContainer(1, -1));
      return const Pass();
    })
    ..add('construction/fromData_copies_valid_bytes', (ctx) {
      final source = Uint8List.fromList([255, 128, 64, 32]);
      final pixels = PixelContainer.fromData(1, 1, source);
      source[0] = 0;
      expect(pixels.data).toEqual(Uint8List.fromList([255, 128, 64, 32]));
      return const Pass();
    })
    ..add('construction/fromData_rejects_wrong_byte_count', (ctx) {
      _expectThrows<ArgumentError>(
        () => PixelContainer.fromData(1, 1, Uint8List(3)),
      );
      return const Pass();
    })
    ..add('pixel_access/setPixel_and_pixelAt_round_trip', (ctx) {
      final pixels = PixelContainer(4, 4);
      pixels.setPixel(1, 2, 200, 100, 50, 255);
      expect(pixels.pixelAt(1, 2) == (200, 100, 50, 255)).toBeTruthy();
      return const Pass();
    })
    ..add('pixel_access/row_major_rgba_byte_layout', (ctx) {
      final pixels = PixelContainer(3, 2);
      pixels.setPixel(2, 1, 11, 22, 33, 44);
      expect(
        pixels.data.sublist(20, 24),
      ).toEqual(Uint8List.fromList([11, 22, 33, 44]));
      return const Pass();
    })
    ..add('pixel_access/out_of_bounds_reads_return_transparent', (ctx) {
      final pixels = PixelContainer(3, 3);
      for (final coordinate in [(-1, 0), (0, -1), (3, 0), (0, 3)]) {
        expect(
          pixels.pixelAt(coordinate.$1, coordinate.$2) == transparent,
        ).toBeTruthy();
      }
      return const Pass();
    })
    ..add('pixel_access/out_of_bounds_writes_are_no_ops', (ctx) {
      final pixels = PixelContainer(2, 2);
      pixels.setPixel(99, 0, 1, 2, 3, 4);
      pixels.setPixel(0, -1, 1, 2, 3, 4);
      expect(pixels.data.every((b) => b == 0)).toBeTruthy();
      return const Pass();
    })
    ..add('pixel_access/valid_writes_reject_channels_outside_rgba8', (ctx) {
      final pixels = PixelContainer(1, 1);
      _expectThrows<RangeError>(() => pixels.setPixel(0, 0, -1, 0, 0, 0));
      _expectThrows<RangeError>(() => pixels.setPixel(0, 0, 0, 256, 0, 0));
      return const Pass();
    })
    ..add('pixel_access/does_not_modify_neighbouring_pixels', (ctx) {
      final pixels = PixelContainer(4, 4);
      pixels.setPixel(2, 1, 255, 0, 0, 255);
      expect(pixels.pixelAt(1, 1) == transparent).toBeTruthy();
      expect(pixels.pixelAt(3, 1) == transparent).toBeTruthy();
      return const Pass();
    })
    ..add('fill/sets_every_pixel_and_overwrites_previous_data', (ctx) {
      final pixels = PixelContainer(3, 3)..setPixel(0, 0, 1, 2, 3, 4);
      pixels.fill(100, 150, 200, 255);
      for (var y = 0; y < pixels.height; y++) {
        for (var x = 0; x < pixels.width; x++) {
          expect(pixels.pixelAt(x, y) == (100, 150, 200, 255)).toBeTruthy();
        }
      }
      return const Pass();
    })
    ..add('fill/works_on_empty_buffers_and_validates_channels', (ctx) {
      PixelContainer(0, 0).fill(1, 2, 3, 4);
      _expectThrows<RangeError>(() => PixelContainer(0, 0).fill(0, 0, 0, 999));
      return const Pass();
    })
    ..add('value_behavior/copy_is_deeply_independent', (ctx) {
      final original = PixelContainer(2, 2)..setPixel(0, 0, 1, 2, 3, 4);
      final copied = original.copy();
      copied.setPixel(0, 0, 99, 99, 99, 99);
      expect(original.pixelAt(0, 0) == (1, 2, 3, 4)).toBeTruthy();
      expect(copied.pixelAt(0, 0) == (99, 99, 99, 99)).toBeTruthy();
      return const Pass();
    })
    ..add('value_behavior/equality_and_hash_include_dimensions_and_bytes', (
      ctx,
    ) {
      final a = PixelContainer.fromData(1, 1, Uint8List.fromList([1, 2, 3, 4]));
      final b = PixelContainer.fromData(1, 1, Uint8List.fromList([1, 2, 3, 4]));
      final c = PixelContainer.fromData(1, 1, Uint8List.fromList([1, 2, 3, 5]));
      expect(a == b).toBeTruthy();
      expect(a.hashCode).toEqual(b.hashCode);
      expect(a == c).toBeFalsy();
      expect(a == PixelContainer(2, 0)).toBeFalsy();
      return const Pass();
    })
    ..add('top_level_parity_helpers/delegate_to_class', (ctx) {
      final pixels = createPixelContainer(2, 2);
      setPixel(pixels, 1, 0, 10, 20, 30, 40);
      expect(pixelAt(pixels, 1, 0) == (10, 20, 30, 40)).toBeTruthy();
      fillPixels(pixels, 9, 8, 7, 6);
      expect(pixelAt(pixels, 0, 1) == (9, 8, 7, 6)).toBeTruthy();
      return const Pass();
    })
    ..add('image_codec/exposes_mime_type_and_round_trips_pixels', (ctx) {
      final codec = StubCodec();
      final original = PixelContainer(2, 1)
        ..setPixel(0, 0, 10, 20, 30, 40)
        ..setPixel(1, 0, 50, 60, 70, 80);
      expect(codec.mimeType).toBe('image/x-stub');
      expect(codec.decode(codec.encode(original)) == original).toBeTruthy();
      return const Pass();
    })
    ..add('image_codec/implementations_report_decode_failures', (ctx) {
      _expectThrows<FormatException>(() => StubCodec().decode(Uint8List(0)));
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}

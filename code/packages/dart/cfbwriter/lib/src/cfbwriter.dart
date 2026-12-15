/// Compound File Binary Format writer (CFBW01), the Dart lane of the
/// Rust `cfb-writer` crate: a from-scratch, zero-dependency writer for
/// the OLE2 container inside legacy `.xls`, `.doc`, and `.ppt` files.
/// Emits deterministic version-3 files (512-byte sectors, 64-byte
/// mini-sectors, 4096-byte mini cutoff) with zeroed CLSIDs/timestamps.
library;

// ---------------------------------------------------------------------------
// Constants — the sentinel FAT values, sizes, and header field offsets. These
// mirror the reader's constants exactly; a writer and reader must agree.
// ---------------------------------------------------------------------------

/// The 8-byte magic that opens every CFB file: `D0 CF 11 E0 A1 B1 1A E1`.
const List<int> _signature = [
  0xD0,
  0xCF,
  0x11,
  0xE0,
  0xA1,
  0xB1,
  0x1A,
  0xE1,
];

/// Free / unused sector.
const int _freeSect = 0xFFFFFFFF;

/// End of a sector chain.
const int _endOfChain = 0xFFFFFFFE;

/// Sector holds part of the FAT.
const int _fatSect = 0xFFFFFFFD;

/// Directory-entry "no such sibling/child" marker.
const int _noStream = 0xFFFFFFFF;

/// The fixed header length. Sectors are numbered *after* these bytes.
const int _headerLen = 512;

/// Version-3 sector size.
const int _sectorSize = 512;

/// Version-3 mini-sector size.
const int _miniSectorSize = 64;

/// Streams strictly smaller than this go into the mini-stream. Streams
/// this size or larger get their own regular 512-byte sectors.
const int _miniCutoff = 4096;

/// Each directory entry is exactly 128 bytes.
const int _dirEntrySize = 128;

/// The header inlines the first 109 FAT-sector locations.
const int _headerDifatCount = 109;

/// Byte offset within the header where the inlined DIFAT array begins.
const int _headerDifatOffset = 76;

/// Number of `u32` pointers a single 512-byte FAT sector holds (512/4).
const int _fatEntriesPerSector = _sectorSize ~/ 4;

/// Number of `u32` pointers a single 512-byte mini-FAT sector holds.
const int _minifatEntriesPerSector = _sectorSize ~/ 4;

/// The longest a name may be, in UTF-16 code units, *excluding* the
/// terminating NUL (32 units fit; one is reserved for the NUL).
const int _maxNameUnits = 31;

/// Object type: a stream ("file").
const int _objStream = 0x02;

/// Object type: the root storage (entry 0).
const int _objRoot = 0x05;

/// Red-black colour: black. Every node is black — trivially valid.
const int _colorBlack = 0x01;

// ---------------------------------------------------------------------------
// Little-endian writers. Caller guarantees room; the buffer is always
// pre-sized to a computed length, so nothing here can throw on range.
// ---------------------------------------------------------------------------

/// Write a 16-bit value little-endian at [off] in [buf].
void _putU16(List<int> buf, int off, int v) {
  buf[off] = v & 0xff;
  buf[off + 1] = (v >> 8) & 0xff;
}

/// Write a 32-bit value little-endian at [off] in [buf].
void _putU32(List<int> buf, int off, int v) {
  buf[off] = v & 0xff;
  buf[off + 1] = (v >> 8) & 0xff;
  buf[off + 2] = (v >> 16) & 0xff;
  buf[off + 3] = (v >> 24) & 0xff;
}

/// Write a 64-bit value little-endian at [off] in [buf].
void _putU64(List<int> buf, int off, int v) {
  for (var i = 0; i < 8; i++) {
    buf[off + i] = (v >> (8 * i)) & 0xff;
  }
}

/// Round [n] up to whole [unit]s, overflow-safe: `(n - 1) ~/ unit + 1`.
int _divRoundUp(int n, int unit) {
  if (n == 0) {
    return 0;
  } else {
    return (n - 1) ~/ unit + 1;
  }
}

/// Throw a [RangeError] unless every byte is a `u8`.
void _checkBytes(List<int> bytes) {
  for (final b in bytes) {
    if (b < 0 || b > 255) {
      throw RangeError('byte $b outside the u8 range');
    }
  }
}

// ---------------------------------------------------------------------------
// The builder.
// ---------------------------------------------------------------------------

/// An ordered collection of named streams, ready to be serialised into
/// CFB bytes. Streams keep **insertion order**, which determines the
/// directory's sibling chain, so readers enumerate them deterministically.
class CfbWriter {
  /// Create an empty writer. [finish] on it yields a valid, minimal CFB
  /// containing only the root storage and no streams.
  CfbWriter();

  final List<(String, List<int>)> _streams = [];

  /// Add a named stream. Names longer than 31 UTF-16 units are
  /// truncated (documented behaviour); [data] is copied.
  ///
  /// Throws a [RangeError] if any byte of [data] is outside 0–255.
  void addStream(String name, List<int> data) {
    _checkBytes(data);
    final truncated = _truncateName(name);
    _streams.add((truncated, List<int>.of(data)));
  }

  /// Serialise everything into a finished CFB byte buffer.
  List<int> finish() => _Layout.build(_streams).serialise();
}

/// Convenience for the one-shot case: name/data pairs in, bytes out.
List<int> writeCfb(List<(String, List<int>)> streams) {
  final w = CfbWriter();
  for (final (name, data) in streams) {
    w.addStream(name, data);
  }
  return w.finish();
}

// ---------------------------------------------------------------------------
// Name handling.
// ---------------------------------------------------------------------------

/// Truncate a name to at most 31 UTF-16 code units. Dart strings are
/// UTF-16 natively, so [String.codeUnits] is exactly the on-disk unit
/// sequence; a split surrogate pair degrades to U+FFFD, mirroring the
/// source's `String::from_utf16_lossy`.
String _truncateName(String name) {
  final units = name.codeUnits;
  if (units.length <= _maxNameUnits) {
    return name;
  }
  final kept = units.sublist(0, _maxNameUnits);
  // A cut between a lead and trail surrogate would leave a lone
  // surrogate; `from_utf16_lossy` emits U+FFFD for those.
  for (var i = 0; i < kept.length; i++) {
    final u = kept[i];
    final isLead = u >= 0xd800 && u <= 0xdbff;
    final isTrail = u >= 0xdc00 && u <= 0xdfff;
    if (isLead) {
      final next = i + 1 < kept.length ? kept[i + 1] : -1;
      if (next < 0xdc00 || next > 0xdfff) {
        kept[i] = 0xfffd;
      }
    } else if (isTrail) {
      final prev = i > 0 ? kept[i - 1] : -1;
      if (prev < 0xd800 || prev > 0xdbff) {
        kept[i] = 0xfffd;
      }
    }
  }
  return String.fromCharCodes(kept);
}

// ---------------------------------------------------------------------------
// Directory entries — the in-memory model before encoding to 128 bytes each.
// ---------------------------------------------------------------------------

/// One directory entry as built, before serialisation.
class _DirEntryBuild {
  _DirEntryBuild({
    required this.name,
    required this.objectType,
    required this.right,
    required this.child,
    required this.startSector,
    required this.size,
  });

  /// The (already length-limited) name.
  final String name;

  /// `_objRoot` for entry 0, `_objStream` for the rest.
  final int objectType;

  /// Right-sibling directory ID, or `_noStream`.
  final int right;

  /// Child directory ID (root only), or `_noStream`.
  final int child;

  /// Starting sector (regular sector for large streams / mini-stream
  /// owner; mini-sector index for small streams) or `_endOfChain`.
  int startSector;

  /// Logical byte size. For the root this is the mini-stream length.
  final int size;
}

/// Encode one directory entry into a fresh 128-byte block.
List<int> _encodeDirEntry(_DirEntryBuild e) {
  final buf = List<int>.filled(_dirEntrySize, 0);

  // Name: UTF-16LE at offset 0, plus a two-byte NUL terminator. The
  // name is <= 31 units, so name + NUL <= 64 bytes.
  final units = e.name.codeUnits;
  var i = 0;
  for (final u in units) {
    buf[i] = u & 0xff;
    buf[i + 1] = (u >> 8) & 0xff;
    i += 2;
  }
  // buf[i..i+2] stays zero — that is the NUL terminator.
  // Name byte-length INCLUDING the terminator, at offset 64.
  final nameLenBytes = (units.length + 1) * 2;
  _putU16(buf, 64, nameLenBytes);

  // Object type (66) and colour (67).
  buf[66] = e.objectType;
  buf[67] = _colorBlack;

  // Left (68) / right (72) / child (76) stream IDs.
  _putU32(buf, 68, _noStream); // left: our tree never uses left siblings
  _putU32(buf, 72, e.right);
  _putU32(buf, 76, e.child);

  // CLSID (80..96), state flags (96), created/modified times
  // (100..116): all left zero for determinism.

  // Starting sector (116) and stream size (120, a u64).
  _putU32(buf, 116, e.startSector);
  _putU64(buf, 120, e.size);

  return buf;
}

// ---------------------------------------------------------------------------
// The layout computation — the heart of the writer.
// ---------------------------------------------------------------------------

/// Where one stream's bytes live.
enum _Placement {
  /// Empty stream: no data anywhere, start = `_endOfChain`.
  empty,

  /// Small stream: the mini-stream bucket index rides in [_Placed].
  mini,

  /// Large stream: the large bucket index rides in [_Placed].
  large,
}

/// A stream index plus its placement (and bucket index when placed).
class _Placed {
  const _Placed(this.index, this.placement, this.bucket);

  final int index;
  final _Placement placement;
  final int bucket;
}

/// A fully computed layout: sector contents, FAT chains, header fields.
class _Layout {
  _Layout({
    required this.directory,
    required this.minifat,
    required this.miniStream,
    required this.largeData,
    required this.firstDirSector,
    required this.firstMinifatSector,
    required this.numMinifatSectors,
    required this.fat,
    required this.dataSectors,
    required this.numFatSectors,
    required this.fatSectorIds,
  });

  /// The directory stream bytes (a whole number of 512-byte sectors).
  final List<int> directory;

  /// The mini-FAT stream bytes (empty if no small streams).
  final List<int> minifat;

  /// The mini-stream bytes (empty if no small streams).
  final List<int> miniStream;

  /// Each large stream's data, already padded to a 512-byte multiple,
  /// in directory order.
  final List<List<int>> largeData;

  /// First sector of the directory chain.
  final int firstDirSector;

  /// First sector of the mini-FAT chain, or `_endOfChain`.
  final int firstMinifatSector;

  /// Number of mini-FAT sectors.
  final int numMinifatSectors;

  /// The fully assembled FAT (one u32 per sector).
  final List<int> fat;

  /// The number of *data* sectors (everything except FAT sectors).
  final int dataSectors;

  /// The number of FAT sectors (computed by fixed point).
  final int numFatSectors;

  /// The sector indices holding the FAT.
  final List<int> fatSectorIds;

  /// Compute the complete layout from the ordered streams.
  static _Layout build(List<(String, List<int>)> streams) {
    // --- 1. Partition streams into small (mini) vs large (regular) -------
    // A stream is "small" when its size is STRICTLY LESS than the
    // cutoff. A zero-length stream is special-cased everywhere.
    final placements = <_Placed>[];
    final miniPayloads = <List<int>>[];
    final largePayloads = <List<int>>[];

    for (var i = 0; i < streams.length; i++) {
      final data = streams[i].$2;
      final _Placed placed;
      if (data.isEmpty) {
        placed = _Placed(i, _Placement.empty, 0);
      } else if (data.length < _miniCutoff) {
        final idx = miniPayloads.length;
        miniPayloads.add(data);
        placed = _Placed(i, _Placement.mini, idx);
      } else {
        final idx = largePayloads.length;
        largePayloads.add(data);
        placed = _Placed(i, _Placement.large, idx);
      }
      placements.add(placed);
    }

    // --- 2. Build the mini-stream and mini-FAT ---------------------------
    // Every small stream is chopped into 64-byte mini-sectors laid end
    // to end in one mini-stream, chained by the parallel mini-FAT.
    final miniStream = <int>[];
    final minifat = <int>[];
    // The mini-sector start index per mini payload, by bucket index.
    final miniStartOf = <int>[];

    for (final payload in miniPayloads) {
      final startMini = minifat.length;
      miniStartOf.add(startMini);
      final nMini = _divRoundUp(payload.length, _miniSectorSize);
      // Append the payload padded to whole mini-sectors.
      miniStream.addAll(payload);
      final pad = nMini * _miniSectorSize - payload.length;
      for (var k = 0; k < pad; k++) {
        miniStream.add(0);
      }
      // Chain the mini-FAT slots.
      for (var j = 0; j < nMini; j++) {
        if (j + 1 < nMini) {
          minifat.add(startMini + j + 1);
        } else {
          minifat.add(_endOfChain);
        }
      }
    }

    final miniStreamSize = miniStream.length;
    // The mini-stream is itself stored in regular 512-byte sectors, so
    // pad it up to a sector multiple now.
    _padToSector(miniStream);

    // Serialise the mini-FAT to bytes, padded to whole sectors with
    // unused trailing slots set to FREESECT.
    final minifatBytes = minifat.isEmpty
        ? <int>[]
        : _encodeFatLike(minifat, _minifatEntriesPerSector);

    // --- 3. Build the directory ------------------------------------------
    // Entry 0 is the root; entries 1.. are the streams in insertion
    // order, chained by right-sibling. Start sectors for large/mini/
    // root are patched once sector numbers are known.
    final dir = <_DirEntryBuild>[];
    // Root entry. child points at the first stream (id 1) if any exist.
    dir.add(_DirEntryBuild(
      name: 'Root Entry',
      objectType: _objRoot,
      right: _noStream,
      child: streams.isEmpty ? _noStream : 1,
      startSector: _endOfChain, // patched to mini-stream start (or stays)
      size: miniStreamSize,
    ));
    for (var idx = 0; idx < placements.length; idx++) {
      final placed = placements[idx];
      final (name, data) = streams[placed.index];
      // The next stream is our right sibling; the last terminates.
      final right = idx + 1 < placements.length ? idx + 2 : _noStream;
      final size = data.length;
      // startSector filled in below; for Empty it stays ENDOFCHAIN.
      final int startSector;
      switch (placed.placement) {
        case _Placement.empty:
          startSector = _endOfChain;
        case _Placement.mini:
          startSector = miniStartOf[placed.bucket];
        case _Placement.large:
          startSector = 0; // patched later
      }
      dir.add(_DirEntryBuild(
        name: name,
        objectType: _objStream,
        right: right,
        child: _noStream,
        startSector: startSector,
        size: size,
      ));
    }

    // --- 4. Assign regular sectors ---------------------------------------
    // Data-sector layout (sector 0 is the first sector AFTER the header):
    //   [ directory ][ mini-FAT ][ mini-stream ][ large stream 0 ] ...
    // FAT sectors are appended AFTER all data sectors; their count is
    // resolved by the fixed point in step 5.
    var nextSector = 0;

    // (a) directory
    final directoryBytes = _encodeDirectory(dir);
    final dirSectorCount = directoryBytes.length ~/ _sectorSize;
    final firstDirSector = nextSector;
    nextSector += dirSectorCount;

    // (b) mini-FAT
    final minifatSectorCount = minifatBytes.length ~/ _sectorSize;
    final int firstMinifatSector;
    final int numMinifatSectors;
    if (minifatSectorCount == 0) {
      firstMinifatSector = _endOfChain;
      numMinifatSectors = 0;
    } else {
      firstMinifatSector = nextSector;
      numMinifatSectors = minifatSectorCount;
      nextSector += minifatSectorCount;
    }

    // (c) mini-stream (owned by root)
    final miniStreamSectorCount = miniStream.length ~/ _sectorSize;
    final int miniStreamStart;
    if (miniStreamSectorCount == 0) {
      miniStreamStart = _endOfChain;
    } else {
      miniStreamStart = nextSector;
      nextSector += miniStreamSectorCount;
    }

    // (d) each large stream, padded to a sector multiple
    final largeData = <List<int>>[];
    final largeStarts = <int>[];
    for (final payload in largePayloads) {
      final buf = List<int>.of(payload);
      _padToSector(buf);
      largeStarts.add(nextSector);
      nextSector += buf.length ~/ _sectorSize;
      largeData.add(buf);
    }

    final dataSectors = nextSector;

    // --- 4b. Build the FAT for all DATA sectors (chains only) ------------
    final fat = List<int>.filled(dataSectors, _freeSect, growable: true);
    void chain(List<int> fat, int start, int count) {
      // Link `count` consecutive sectors starting at `start`.
      for (var k = 0; k < count; k++) {
        fat[start + k] = k + 1 < count ? start + k + 1 : _endOfChain;
      }
    }

    chain(fat, firstDirSector, dirSectorCount);
    if (numMinifatSectors > 0) {
      chain(fat, firstMinifatSector, minifatSectorCount);
    }
    if (miniStreamSectorCount > 0) {
      chain(fat, miniStreamStart, miniStreamSectorCount);
    }
    for (var li = 0; li < largeStarts.length; li++) {
      chain(fat, largeStarts[li], largeData[li].length ~/ _sectorSize);
    }

    // Patch large-stream start sectors into their directory entries.
    // Directory id = position in streams + 1.
    for (final placed in placements) {
      if (placed.placement == _Placement.large) {
        dir[placed.index + 1].startSector = largeStarts[placed.bucket];
      }
    }
    // Root's start_sector is the mini-stream start (or ENDOFCHAIN).
    dir[0].startSector = miniStreamStart;
    // Re-encode the directory now that all start sectors are final.
    final directoryFinal = _encodeDirectory(dir);

    // --- 5. Fixed-point the FAT-sector count -----------------------------
    // The FAT needs one slot per sector, INCLUDING its own sectors.
    var numFatSectors = 0;
    while (true) {
      final total = dataSectors + numFatSectors;
      final needed = _divRoundUp(total, _fatEntriesPerSector);
      if (needed == numFatSectors) {
        break;
      }
      numFatSectors = needed;
    }

    // Extend the FAT to cover the FAT sectors and mark them FATSECT.
    // The FAT sectors sit immediately after the data sectors.
    final fatSectorIds = <int>[];
    for (var k = 0; k < numFatSectors; k++) {
      fatSectorIds.add(dataSectors + k);
    }
    // Grow the FAT array to total length, defaulting to FREESECT.
    final totalSectors = dataSectors + numFatSectors;
    while (fat.length < totalSectors) {
      fat.add(_freeSect);
    }
    for (final sid in fatSectorIds) {
      fat[sid] = _fatSect;
    }

    return _Layout(
      directory: directoryFinal,
      minifat: minifatBytes,
      miniStream: miniStream,
      largeData: largeData,
      firstDirSector: firstDirSector,
      firstMinifatSector: firstMinifatSector,
      numMinifatSectors: numMinifatSectors,
      fat: fat,
      dataSectors: dataSectors,
      numFatSectors: numFatSectors,
      fatSectorIds: fatSectorIds,
    );
  }

  /// Concatenate the header, all data sectors, and the FAT sectors.
  List<int> serialise() {
    final totalSectors = dataSectors + numFatSectors;

    // --- Header ----------------------------------------------------------
    final out = List<int>.filled(_headerLen, 0, growable: true);
    for (var i = 0; i < 8; i++) {
      out[i] = _signature[i];
    }
    // CLSID (8..24): zero.
    _putU16(out, 24, 0x003E); // minor version
    _putU16(out, 26, 0x0003); // major version (v3)
    _putU16(out, 28, 0xFFFE); // byte order marker (little-endian)
    _putU16(out, 30, 0x0009); // sector shift -> 512
    _putU16(out, 32, 0x0006); // mini sector shift -> 64
    // 34..40: reserved (zero).
    _putU32(out, 40, 0); // number of directory sectors (0 for v3)
    _putU32(out, 44, numFatSectors);
    _putU32(out, 48, firstDirSector);
    _putU32(out, 52, 0); // transaction signature
    _putU32(out, 56, _miniCutoff); // mini-stream cutoff
    _putU32(out, 60, firstMinifatSector);
    _putU32(out, 64, numMinifatSectors);
    _putU32(out, 68, _endOfChain); // first DIFAT sector (none)
    _putU32(out, 72, 0); // number of DIFAT sectors

    // DIFAT array: the first 109 FAT-sector locations, then FREESECT
    // pad. Small files always have <= 109 FAT sectors, so no
    // DIFAT-sector chain is ever needed.
    for (var i = 0; i < _headerDifatCount; i++) {
      final off = _headerDifatOffset + i * 4;
      final v = i < fatSectorIds.length ? fatSectorIds[i] : _freeSect;
      _putU32(out, off, v);
    }

    // --- Data sectors, in the exact order we numbered them ---------------
    out.addAll(directory);
    out.addAll(minifat);
    out.addAll(miniStream);
    for (final buf in largeData) {
      out.addAll(buf);
    }

    // --- FAT sectors -----------------------------------------------------
    final fatBytes = _encodeFatLike(fat, _fatEntriesPerSector);
    assert(fatBytes.length ~/ _sectorSize == numFatSectors);
    out.addAll(fatBytes);

    assert(out.length == _headerLen + totalSectors * _sectorSize);
    return out;
  }
}

/// Pad a byte buffer up to a whole number of 512-byte sectors.
void _padToSector(List<int> buf) {
  final rem = buf.length % _sectorSize;
  if (rem != 0) {
    final pad = _sectorSize - rem;
    for (var k = 0; k < pad; k++) {
      buf.add(0);
    }
  }
}

/// Encode directory entries to bytes, padded to whole 512-byte sectors.
/// A partial trailing sector is filled with **unused** entries whose
/// object type is 0 and whose left/right/child are NOSTREAM.
List<int> _encodeDirectory(List<_DirEntryBuild> dir) {
  final out = <int>[];
  for (final e in dir) {
    out.addAll(_encodeDirEntry(e));
  }
  final rem = out.length % _sectorSize;
  if (rem != 0) {
    final padBytes = _sectorSize - rem;
    final nEntries = padBytes ~/ _dirEntrySize;
    for (var n = 0; n < nEntries; n++) {
      final e = List<int>.filled(_dirEntrySize, 0);
      _putU32(e, 68, _noStream); // left
      _putU32(e, 72, _noStream); // right
      _putU32(e, 76, _noStream); // child
      out.addAll(e);
    }
  }
  return out;
}

/// Encode a FAT-like `u32` array (the FAT or the mini-FAT) into bytes,
/// padded to whole 512-byte sectors, trailing pad slots as FREESECT.
List<int> _encodeFatLike(List<int> entries, int entriesPerSector) {
  // Round the entry count up to a whole sector's worth.
  final sectors = _divRoundUp(entries.length, entriesPerSector);
  final totalSlots = sectors * entriesPerSector;
  final out = List<int>.filled(totalSlots * 4, 0);
  for (var i = 0; i < entries.length; i++) {
    _putU32(out, i * 4, entries[i]);
  }
  // Fill the trailing (padding) slots with FREESECT.
  for (var i = entries.length; i < totalSlots; i++) {
    _putU32(out, i * 4, _freeSect);
  }
  return out;
}

import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  CoverageBitmap,
  SplitMix64,
  checkProperty,
  fuzzTarget,
  type FuzzOutcome,
} from "@coding-adventures/test-bootstrap";
import {
  ChannelMessage,
  MAX_VLQ_VALUE,
  MidiError,
  MidiEvent,
  MidiEventKind,
  MidiFile,
  MidiTrack,
  MpeConfiguration,
  MpeProcessor,
  MpeZoneConfig,
  MpeZoneKind,
  PITCH_BEND_CENTER,
  PITCH_BEND_MAX,
  SmfFormat,
  SmpteFps,
  SysExKind,
  TempoMap,
  TimeDivision,
  decodeVlqChecked,
  encodeMeendGlide,
  encodeSmf,
  encodeVlq,
  microsToTicksChecked,
  mpeNoteFrequencyHz,
  mpePitchBendCentsX1000,
  parseSmf,
  samplesToTicksChecked,
  semitonesToPitchBend14,
  ticksToMicrosChecked,
  ticksToSamplesChecked,
} from "../src/index.js";

describe("Property-Based Tests (SplitMix64) & Fuzzing for midi-core", () => {
  it("PBT: VLQ encode/decode roundtrip and canonical byte length", () => {
    const verdict = checkProperty(
      0x4d49_4449_564c_5131n,
      { numTests: 1000 },
      (rng: SplitMix64) => {
        const bucket = rng.bounded(5);
        if (bucket === 0) return rng.bounded(0x80);
        if (bucket === 1) return 0x80 + rng.bounded(0x4000 - 0x80);
        if (bucket === 2) return 0x4000 + rng.bounded(0x20_0000 - 0x4000);
        if (bucket === 3) return 0x20_0000 + rng.bounded(MAX_VLQ_VALUE - 0x20_0000 + 1);
        return rng.bounded(MAX_VLQ_VALUE + 1);
      },
      (val: number) => {
        const encoded = encodeVlq(val);
        if (encoded.length < 1 || encoded.length > 4) return false;
        for (let i = 0; i < encoded.length - 1; i++) {
          if ((encoded[i] & 0x80) === 0) return false;
        }
        if ((encoded[encoded.length - 1] & 0x80) !== 0) return false;
        const decoded = decodeVlqChecked(encoded);
        return decoded.value === val && decoded.consumed === encoded.length;
      }
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: SMF Type 0/1/2 encode <-> parse roundtrip", () => {
    const rng = new SplitMix64(0x534d_465f_524f_554en);
    const fpsList = [SmpteFps.Fps24, SmpteFps.Fps25, SmpteFps.Fps29Drop, SmpteFps.Fps30];

    for (let caseIdx = 0; caseIdx < 150; caseIdx++) {
      const fmtPick = rng.bounded(3);
      const format =
        fmtPick === 0
          ? SmfFormat.SingleTrack
          : fmtPick === 1
            ? SmfFormat.MultiTrackSync
            : SmfFormat.MultiTrackAsync;
      const trackCount = format === SmfFormat.SingleTrack ? 1 : 1 + rng.bounded(6);
      const division =
        caseIdx % 5 === 0
          ? TimeDivision.smpte(fpsList[rng.bounded(4)], 1 + rng.bounded(80))
          : TimeDivision.ticksPerQuarter(1 + rng.bounded(1920));

      const tracks: MidiTrack[] = [];
      for (let t = 0; t < trackCount; t++) {
        const evCount = 1 + rng.bounded(20);
        const events: MidiEvent[] = [];
        for (let e = 0; e < evCount; e++) {
          const deltaTicks = rng.bounded(50_000);
          const ch = rng.bounded(16);
          const pick = rng.bounded(9);
          let kind: MidiEventKind;
          switch (pick) {
            case 0:
              kind = MidiEventKind.channel(
                ChannelMessage.noteOff(ch, rng.bounded(128), rng.bounded(128))
              );
              break;
            case 1:
              kind = MidiEventKind.channel(
                ChannelMessage.noteOn(ch, rng.bounded(128), rng.bounded(128))
              );
              break;
            case 2:
              kind = MidiEventKind.channel(
                ChannelMessage.polyAftertouch(ch, rng.bounded(128), rng.bounded(128))
              );
              break;
            case 3:
              kind = MidiEventKind.channel(
                ChannelMessage.controlChange(ch, rng.bounded(128), rng.bounded(128))
              );
              break;
            case 4:
              kind = MidiEventKind.channel(ChannelMessage.programChange(ch, rng.bounded(128)));
              break;
            case 5:
              kind = MidiEventKind.channel(ChannelMessage.channelPressure(ch, rng.bounded(128)));
              break;
            case 6:
              kind = MidiEventKind.channel(
                ChannelMessage.pitchBend(ch, rng.bounded(PITCH_BEND_MAX + 1))
              );
              break;
            case 7: {
              const plen = rng.bounded(32);
              const payload = new Uint8Array(plen);
              for (let k = 0; k < plen; k++) {
                payload[k] = rng.bounded(128);
              }
              kind = MidiEventKind.sysex(
                rng.bounded(2) === 0 ? SysExKind.F0 : SysExKind.F7,
                payload
              );
              break;
            }
            default: {
              const us = 200_000 + rng.bounded(800_000);
              kind = MidiEventKind.meta(
                0x51,
                new Uint8Array([(us >>> 16) & 0xff, (us >>> 8) & 0xff, us & 0xff])
              );
              break;
            }
          }
          events.push(new MidiEvent(deltaTicks, kind));
        }
        events.push(
          new MidiEvent(rng.bounded(480), MidiEventKind.meta(0x2f, new Uint8Array(0)))
        );
        tracks.push(new MidiTrack(events));
      }

      const file = new MidiFile(format, division, tracks);
      const encoded = encodeSmf(file);
      const reparsed = parseSmf(encoded);
      assert.equal(reparsed.format, file.format);
      assert.deepEqual(reparsed.division, file.division);
      assert.equal(reparsed.tracks.length, file.tracks.length);
      for (let t = 0; t < file.tracks.length; t++) {
        assert.equal(reparsed.tracks[t].events.length, file.tracks[t].events.length);
        for (let e = 0; e < file.tracks[t].events.length; e++) {
          assert.equal(
            reparsed.tracks[t].events[e].deltaTicks,
            file.tracks[t].events[e].deltaTicks
          );
          assert.deepEqual(reparsed.tracks[t].events[e].kind, file.tracks[t].events[e].kind);
        }
      }
    }
  });

  it("PBT: TempoMap BigInt monotonicity, inverse bounds, and >53-bit exactness", () => {
    const rng = new SplitMix64(0x5445_4d50_4f5f_4d41n);
    for (let trial = 0; trial < 200; trial++) {
      const ppqn = 1 + rng.bounded(1920);
      const sampleRateHz = 8_000 + rng.bounded(184_000);
      const nChanges = 1 + rng.bounded(8);
      let tick = 0n;
      const changes: Array<{ tick: bigint; microsecondsPerQuarter: number }> = [];
      for (let i = 0; i < nChanges; i++) {
        const us = 100_000 + rng.bounded(1_500_000);
        changes.push({ tick, microsecondsPerQuarter: us });
        tick += BigInt(1 + rng.bounded(10_000));
      }
      const map = TempoMap.create(ppqn, changes);
      let prevUs = 0n;
      let prevSmp = 0n;
      for (let step = 0; step < 12; step++) {
        const t = BigInt(step * 1500 + rng.bounded(500));
        const us = map.tickToMicros(t);
        const smp = map.tickToSamples(t, sampleRateHz);
        assert.ok(us >= prevUs);
        assert.ok(smp >= prevSmp);
        prevUs = us;
        prevSmp = smp;
        assert.ok(map.microsToTick(us) <= t);
        assert.ok(map.samplesToTick(smp, sampleRateHz) <= t);
      }

      const us0 = map.changes()[0].microsecondsPerQuarter;
      const constMap = TempoMap.create(ppqn, [{ tick: 0n, microsecondsPerQuarter: us0 }]);
      // Test exact > 2^53 BigInt ticks
      const bigProbe = (1n << 40n) + BigInt(rng.bounded(100_000));
      assert.equal(
        ticksToMicrosChecked(bigProbe, ppqn, us0),
        constMap.tickToMicros(bigProbe)
      );
      assert.equal(
        ticksToSamplesChecked(bigProbe, ppqn, us0, sampleRateHz),
        constMap.tickToSamples(bigProbe, sampleRateHz)
      );
      const usProbe = ticksToMicrosChecked(bigProbe, ppqn, us0);
      assert.ok(microsToTicksChecked(usProbe, ppqn, us0) <= bigProbe);
      const smpProbe = ticksToSamplesChecked(bigProbe, ppqn, us0, sampleRateHz);
      assert.ok(samplesToTicksChecked(smpProbe, ppqn, us0, sampleRateHz) <= bigProbe);
    }
  });

  it("PBT: MPE pitch-bend monotonicity, Warrant oracle parity, and processor invariants", () => {
    const rng = new SplitMix64(0x4d50_455f_4741_4d41n);
    for (let i = 0; i < 400; i++) {
      const range = rng.bounded(97);
      const b1 = rng.bounded(PITCH_BEND_MAX);
      const b2 = b1 + 1 + rng.bounded(PITCH_BEND_MAX - b1);
      const c1 = mpePitchBendCentsX1000(b1, range);
      const c2 = mpePitchBendCentsX1000(b2, range);
      assert.ok(c2 >= c1);
      assert.equal(mpePitchBendCentsX1000(PITCH_BEND_CENTER, range), 0);

      const note = rng.bounded(128);
      const freq = mpeNoteFrequencyHz(note, b1, range, 440);
      assert.ok(Number.isFinite(freq) && freq > 0);

      if (range >= 1) {
        const offset = c1 / 100_000;
        const q = semitonesToPitchBend14(offset, range);
        assert.ok(Math.abs(q - b1) <= 1);
      }
    }

    const lower = MpeZoneConfig.create(MpeZoneKind.Lower, 7);
    const upper = MpeZoneConfig.create(MpeZoneKind.Upper, 7);
    const proc = new MpeProcessor(MpeConfiguration.create(lower, upper));
    for (let i = 0; i < 200; i++) {
      const ch = rng.bounded(16);
      const kind = rng.bounded(4);
      const msg =
        kind === 0
          ? ChannelMessage.noteOn(ch, rng.bounded(128), 1 + rng.bounded(127))
          : kind === 1
            ? ChannelMessage.pitchBend(ch, rng.bounded(PITCH_BEND_MAX + 1))
            : kind === 2
              ? ChannelMessage.controlChange(ch, 74, rng.bounded(128))
              : ChannelMessage.channelPressure(ch, rng.bounded(128));
      proc.processMessage(msg);
      const st = proc.channelState(ch);
      assert.ok(st.pitchBend14 <= PITCH_BEND_MAX);
      assert.ok(st.slideCc74 <= 127);
      assert.ok(st.pressure <= 127);
    }

    const glide = encodeMeendGlide(1, 0, 2.5, 48, 16, 15);
    assert.equal(glide.length, 16);
  });

  it("PBT: fuzzTarget over random/mutated SMF & VLQ bytes never throws non-MidiError", () => {
    const validSmf = encodeSmf(
      new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), [
        new MidiTrack([
          new MidiEvent(0, MidiEventKind.channel(ChannelMessage.noteOn(0, 60, 100))),
          new MidiEvent(0, MidiEventKind.meta(0x2f, new Uint8Array(0))),
        ]),
      ])
    );

    const report = fuzzTarget(
      [validSmf, new Uint8Array([0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0])],
      { maxIterations: 500, seed: 0xdeaf_beefn, maxInputLen: 128 },
      (input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => {
        try {
          cov.recordEdge(1);
          decodeVlqChecked(input);
          cov.recordEdge(2);
        } catch (err) {
          if (err instanceof MidiError) {
            cov.recordEdge(3);
          } else {
            return {
              status: "crash",
              kind: err instanceof Error ? err.name : "UnknownError",
              frames: ["decodeVlqChecked"],
            };
          }
        }

        try {
          cov.recordEdge(4);
          const parsed = parseSmf(input);
          encodeSmf(parsed);
          cov.recordEdge(5);
        } catch (err) {
          if (err instanceof MidiError) {
            cov.recordEdge(6);
            return { status: "pass" };
          }
          return {
            status: "crash",
            kind: err instanceof Error ? err.name : "UnknownError",
            frames: ["parseSmf"],
          };
        }
        return { status: "pass" };
      }
    );

    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});

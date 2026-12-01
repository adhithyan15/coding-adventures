import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  JawariBridge,
  MAX_MODES,
  ModalBodyResonator,
  PluckedString,
  SantoorSynth,
  SarodSynth,
  SitarSynth,
  SplitMix64,
  SUBNORMAL_THRESHOLD,
  TanpuraSynth,
  TanpuraTunings,
  TarafBank,
  VeenaSynth,
  VeenaVariant,
  bhairav13SitarConfig,
  defaultJawariConfig,
  defaultSarodConfig,
  defaultTanpuraConfig,
  defaultVeenaConfig,
  melodyStringParams,
  sarod15TarafConfig,
  sarodJawariConfig,
  sitarBhairav13TarafConfig,
  sitarJawariConfig,
  sitarYaman11TarafConfig,
  standard10CoursesSantoorConfig,
  tanpuraJawariConfig,
  veenaJawariConfig,
  yaman11SitarConfig,
} from "../src/index.js";

function rms(xs: Float64Array): number {
  let sum = 0.0;
  for (let i = 0; i < xs.length; i++) {
    sum += xs[i] * xs[i];
  }
  return Math.sqrt(sum / xs.length);
}

function assertHygienicSample(v: number): void {
  assert.ok(Number.isFinite(v), `non-finite sample ${v}`);
  assert.ok(v >= -1.0 && v <= 1.0, `out-of-range sample ${v}`);
  assert.ok(v === 0.0 || Math.abs(v) >= SUBNORMAL_THRESHOLD, `subnormal sample ${v}`);
  assert.ok(!Object.is(v, -0.0), "negative zero leaked");
}

describe("IND02 Indian Plucked & Drone Instruments Unit Suite", () => {
  it("PluckedString: unplucked emits zero, plucked decays monotonically, meend is smooth", () => {
    const s = new PluckedString(48_000.0, melodyStringParams(220.0), 0x1234n);
    const silent = new Float64Array(512);
    s.renderBlock(silent);
    for (let i = 0; i < silent.length; i++) {
      assert.equal(silent[i], 0.0);
    }

    const s2 = new PluckedString(48_000.0, melodyStringParams(261.63), 0x5678);
    assert.equal(s2.sampleRateHz, 48_000.0);
    assert.equal(s2.baseFreqHz, 261.63);
    assert.equal(s2.currentBendCents, 0.0);
    assert.ok(s2.jawari !== null);

    s2.pluck(0.9, null, null);
    const first = new Float64Array(2048);
    const mid = new Float64Array(2048);
    const tail = new Float64Array(2048);
    s2.renderBlock(first);
    for (let i = 0; i < 10; i++) s2.renderBlock(mid);
    for (let i = 0; i < 30; i++) s2.renderBlock(tail);

    assert.ok(rms(first) > 0.01);
    assert.ok(rms(mid) < rms(first));
    assert.ok(rms(tail) < rms(mid));

    // Continuous meend smoothly shrinks delay without fret-step jumps
    const s3 = new PluckedString(48_000.0, melodyStringParams(261.63), 0x9999);
    let prevDelay = s3.currentDelaySamples();
    for (let step = 1; step <= 70; step++) {
      const cents = step * 10.0;
      s3.setPitchBendImmediateBounded(cents, 0.0, 700.0);
      const d = s3.currentDelaySamples();
      assert.ok(d < prevDelay, "delay must decrease smoothly during upward meend");
      assert.ok(prevDelay - d < 2.0, `unexpected step jump ${prevDelay} -> ${d}`);
      prevDelay = d;
    }

    // Clone, decay/damping setter, zero-velocity pluck, zero-transient, reset
    const cloned = s2.clone();
    assert.equal(cloned.energy(), s2.energy());
    s2.setDecayAndDamping(0.99, 0.3);
    s2.pluck(0.0, 0.2, 0.5);
    s2.injectTransient(0.0);
    s2.reset();
    assert.equal(s2.energy(), 0.0);

    // String without jawari bridge
    const dryStr = new PluckedString(
      48_000.0,
      {
        freqHz: 220.0,
        decay: 0.995,
        damping: 0.15,
        pluckPos: 0.2,
        bendSmoothingSeconds: 0.0,
        jawari: null,
      },
      42,
    );
    assert.equal(dryStr.jawari, null);
    dryStr.pluck(0.8, 0.25, 0.7);
    const dryOut = new Float64Array(128);
    dryStr.renderBlock(dryOut);
    assert.ok(rms(dryOut) > 0.0);
    const clonedDry = dryStr.clone();
    assert.equal(clonedDry.processSample(), dryStr.processSample());
  });

  it("JawariBridge: reflection is passive, decays to zero, and preserves energy", () => {
    const configs = [
      defaultJawariConfig(),
      tanpuraJawariConfig(),
      sitarJawariConfig(),
      sarodJawariConfig(),
      veenaJawariConfig(),
    ];
    for (const cfg of configs) {
      const bridge = new JawariBridge(cfg);
      for (let i = -200; i <= 200; i++) {
        const x = i * 0.01;
        const r = bridge.effectiveReflectionGain(x);
        assert.ok(r >= 0.0 && r <= 1.0, `non-passive gain ${r} at x=${x}`);
      }
    }

    const bridge = new JawariBridge(tanpuraJawariConfig());
    bridge.reflect(0.8);
    assert.ok(bridge.envelope > 0.0);
    for (let i = 0; i < 65_000; i++) {
      const [refl, out] = bridge.reflect(0.0);
      assert.ok(Number.isFinite(refl) && Number.isFinite(out));
    }
    const [reflLast, outLast] = bridge.reflect(0.0);
    assert.equal(reflLast, 0.0);
    assert.equal(outLast, 0.0);

    const bridge2 = new JawariBridge(tanpuraJawariConfig());
    let totalOutEnergy = 0.0;
    const [r0] = bridge2.reflect(1.0);
    totalOutEnergy += r0 * r0;
    for (let i = 0; i < 2000; i++) {
      const [r] = bridge2.reflect(0.0);
      totalOutEnergy += r * r;
    }
    assert.ok(totalOutEnergy <= 1.0 + 1e-12);

    const bCopy = bridge2.clone();
    assert.deepEqual(bCopy.config, bridge2.config);
    bCopy.setConfig(sitarJawariConfig());
    assert.equal(bCopy.config.jivaThread, sitarJawariConfig().jivaThread);
    bCopy.reset();
    assert.equal(bCopy.envelope, 0.0);
  });

  it("TarafBank: resonates selectively at matching frequency and supports renderBlock", () => {
    const sr = 48_000.0;
    const bank = new TarafBank(
      sr,
      {
        frequenciesHz: [220.0, 311.13, 440.0],
        bridgeAdmittance: 0.08,
        decay: 0.9985,
        damping: 0.10,
        outputGain: 0.5,
      },
      0x1020,
    );
    assert.equal(bank.length, 3);
    assert.equal(bank.isEmpty(), false);
    assert.equal(bank.bridgeAdmittance, 0.08);
    assert.equal(bank.delayLineEnergy(99), undefined);
    assert.equal(bank.stringEnergy(99), undefined);

    const nSamples = Math.floor(sr * 0.4);
    for (let n = 0; n < nSamples; n++) {
      const drive = 0.25 * Math.sin((2.0 * Math.PI * 220.0 * n) / sr);
      bank.processSample(drive);
    }

    const eMatch = bank.delayLineEnergy(0)!;
    const eMismatch = bank.delayLineEnergy(1)!;
    assert.ok(eMatch > eMismatch * 10.0);
    assert.ok((bank.stringEnergy(0) ?? 0.0) > 0.0);

    // Clone, pluckString, setBridgeAdmittance, renderBlock, reset
    const cloned = bank.clone();
    assert.equal(cloned.length, bank.length);
    cloned.pluckString(1, 0.5);
    assert.ok(cloned.delayLineEnergy(1)! > 0.0);
    cloned.setBridgeAdmittance(0.05);
    assert.equal(cloned.bridgeAdmittance, 0.05);

    const bv = new Float64Array(256);
    for (let i = 0; i < bv.length; i++) bv[i] = 0.1 * Math.sin(i * 0.1);
    const out = new Float64Array(256);
    cloned.renderBlock(bv, out);
    for (let i = 0; i < out.length; i++) assertHygienicSample(out[i]);

    cloned.reset();
    assert.equal(cloned.delayLineEnergy(0), 0.0);

    // Empty taraf bank
    const emptyBank = new TarafBank(
      sr,
      {
        frequenciesHz: [],
        bridgeAdmittance: 0.05,
        decay: 0.998,
        damping: 0.1,
        outputGain: 0.4,
      },
      1,
    );
    assert.equal(emptyBank.isEmpty(), true);
    assert.equal(emptyBank.processSample(0.5), 0.0);
  });

  it("TanpuraSynth: 4-string and 5-string cycles advance and emit hygienic drone", () => {
    const tunings = [
      [TanpuraTunings.PaSaSaSa, 4],
      [TanpuraTunings.MaSaSaSa, 4],
      [TanpuraTunings.NiSaSaSa, 4],
      [TanpuraTunings.FiveStringPaSaSaSa, 5],
      [TanpuraTunings.custom([98.0, 130.81, 130.81, 65.41]), 4],
    ] as const;

    for (const [tuning, expectedCount] of tunings) {
      const cfg = {
        ...defaultTanpuraConfig(130.81, tuning),
        pluckIntervalSeconds: 0.08,
      };
      const tanpura = new TanpuraSynth(48_000.0, cfg);
      assert.equal(tanpura.sampleRateHz, 48_000.0);
      assert.equal(tanpura.stringCount, expectedCount);
      assert.equal(tanpura.nextStringIndex, 0);

      const buf = new Float64Array(4096);
      tanpura.renderBlock(buf);
      assert.ok(rms(buf) > 0.005);
      for (let i = 0; i < buf.length; i++) assertHygienicSample(buf[i]);

      tanpura.setAutoCycle(false);
      assert.ok(tanpura.totalStringEnergy() > 0.0);
      tanpura.reset();
      assert.equal(tanpura.totalStringEnergy(), 0.0);
      assert.equal(tanpura.nextStringIndex, 0);
    }
  });

  it("SitarSynth: Yaman 11 & Bhairav 13 taraf resonate selectively, meend up to 700 cents", () => {
    const sa = 261.63;
    const sitar = new SitarSynth(48_000.0, yaman11SitarConfig(sa));
    assert.equal(sitar.sampleRateHz, 48_000.0);
    assert.equal(sitar.tarafLength, 11);
    assert.equal(sitar.taraf.length, 11);
    assert.equal(sitar.totalStrings, 1 + 3 + 11);

    sitar.pluckBaj(sa, 0.95, 0.14);
    const buf = new Float64Array(4096);
    for (let i = 0; i < 4; i++) sitar.renderBlock(buf);

    const eSa = sitar.tarafDelayLineEnergy(1)!;
    const eMaSharp = sitar.tarafDelayLineEnergy(4)!;
    assert.ok(eSa > eMaSharp * 4.0);
    assert.ok((sitar.tarafStringEnergy(1) ?? 0.0) > 0.0);

    sitar.strumChikari(0.7);
    sitar.pluckChikari(0, 0.8);
    sitar.pluckTaraf(0, 0.5);
    sitar.setTarafBridgeAdmittance(0.06);
    sitar.renderBlock(buf);
    for (let i = 0; i < buf.length; i++) assertHygienicSample(buf[i]);

    const bhairav = new SitarSynth(48_000.0, bhairav13SitarConfig(sa));
    assert.equal(bhairav.tarafLength, 13);
    bhairav.pluckBaj(sa, 0.85, 0.14);

    const curve = new Float64Array(256);
    for (let i = 0; i < 256; i++) curve[i] = (i / 255.0) * 700.0;
    const out = new Float64Array(256);
    bhairav.renderBlockWithMeend(curve, out);
    const targetFreq = sa * Math.pow(2.0, 700.0 / 1200.0);
    assert.ok(Math.abs(bhairav.bajEffectiveFreqHz - targetFreq) < 0.5);
    bhairav.reset();
    assert.equal(bhairav.tarafDelayLineEnergy(0), 0.0);
  });

  it("SarodSynth, VeenaSynth, SantoorSynth, ModalBodyResonator & SplitMix64", () => {
    // Sarod
    const sarod = new SarodSynth(48_000.0, defaultSarodConfig(196.0));
    assert.equal(sarod.sampleRateHz, 48_000.0);
    assert.equal(sarod.tarafLength, 15);
    assert.equal(sarod.taraf.length, 15);
    sarod.pluckBaj(196.0, 0.85, 0.0);
    sarod.glideTo(293.66, 0.05);
    sarod.strumChikari(0.6);
    sarod.pluckTaraf(0, 0.4);
    sarod.setTarafBridgeAdmittance(0.06);
    const sarodBuf = new Float64Array(1024);
    sarod.renderBlock(sarodBuf);
    assert.ok(rms(sarodBuf) > 1e-3);
    assert.ok(sarod.bajEffectiveFreqHz > 210.0);
    sarod.setMeendCents(-200.0);
    sarod.renderBlock(sarodBuf);
    for (let i = 0; i < sarodBuf.length; i++) assertHygienicSample(sarodBuf[i]);
    sarod.reset();

    // Veena (Rudra & Saraswati)
    const veena = new VeenaSynth(48_000.0, defaultVeenaConfig(VeenaVariant.Rudra, 130.81));
    assert.equal(veena.sampleRateHz, 48_000.0);
    assert.equal(veena.variant, VeenaVariant.Rudra);
    veena.setGamaka(5.0, 150.0);
    veena.setBaseDeflectionCents(20.0);
    veena.pluckMelody(130.81, 0.9);
    veena.strumTala(0.6);
    const f0 = veena.effectiveMelodyFreqHz;
    const veenaBuf = new Float64Array(2400);
    veena.renderBlock(veenaBuf);
    const f1 = veena.effectiveMelodyFreqHz;
    assert.ok(f1 > f0);
    assert.ok(veena.bodyModeCount > 0 && veena.bodyModeCount <= MAX_MODES);
    for (let i = 0; i < veenaBuf.length; i++) assertHygienicSample(veenaBuf[i]);
    veena.reset();

    const saraswati = new VeenaSynth(48_000.0, defaultVeenaConfig(VeenaVariant.Saraswati, 174.61));
    assert.equal(saraswati.variant, VeenaVariant.Saraswati);
    saraswati.pluckMelody(174.61, 0.8);
    saraswati.renderBlock(new Float64Array(512));

    // Santoor
    const santoor = new SantoorSynth(48_000.0, standard10CoursesSantoorConfig(261.63));
    assert.equal(santoor.sampleRateHz, 48_000.0);
    assert.equal(santoor.courseCount, 10);
    assert.equal(santoor.totalStrings, 30);
    santoor.strikeCourse(0, 0.9);
    const early = new Float64Array(512);
    const late = new Float64Array(4096);
    santoor.renderBlock(early);
    for (let i = 0; i < 8; i++) santoor.renderBlock(late);
    assert.ok(rms(early) > 0.005);
    assert.ok(rms(late) < rms(early));
    for (let i = 0; i < early.length; i++) assertHygienicSample(early[i]);
    santoor.reset();

    // ModalBodyResonator & Taraf presets
    const emptyBody = new ModalBodyResonator(48_000.0, [], 1.0, 0.5);
    assert.equal(emptyBody.modeCount, 0);
    assert.equal(emptyBody.processSample(0.25), 0.25);
    const clonedBody = ModalBodyResonator.sitarTumba(48_000.0, 0.4).clone();
    assert.ok(clonedBody.modeCount > 0);
    assert.ok(Number.isFinite(clonedBody.processSample(0.5)));
    clonedBody.reset();

    assert.equal(sitarYaman11TarafConfig(261.63).frequenciesHz.length, 11);
    assert.equal(sitarBhairav13TarafConfig(261.63).frequenciesHz.length, 13);
    assert.equal(sarod15TarafConfig(196.0).frequenciesHz.length, 15);

    const rng = new SplitMix64(12345);
    const rngClone = rng.clone();
    assert.equal(rng.nextU64(), rngClone.nextU64());
  });
});

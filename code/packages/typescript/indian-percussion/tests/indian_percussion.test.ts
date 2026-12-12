import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  Bayan,
  BayanStroke,
  Bol,
  Dayan,
  DayanStroke,
  Dholak,
  DholakStroke,
  Ghatam,
  GhatamStroke,
  HelmholtzCavity,
  InstrumentKind,
  Kanjira,
  KanjiraStroke,
  ModalBank,
  ModalResonator,
  Mridangam,
  MridangamStroke,
  Pakhawaj,
  PakhawajStroke,
  PercussionInstrument,
  SplitMix64,
  StrikeExcitation,
  SUBNORMAL_THRESHOLD,
  Tabla,
  TablaStroke,
  TalaRenderer,
  defaultBayanConfig,
  defaultDayanConfig,
  defaultDholakConfig,
  defaultGhatamConfig,
  defaultKanjiraConfig,
  defaultMridangamConfig,
  defaultPakhawajConfig,
  defaultTablaConfig,
  maxDerivedFreqHz,
  parseBolToken,
  parseBols,
  validateModeSpec,
} from "../src/index.js";

function energy(samples: Float64Array): number {
  let sum = 0.0;
  for (let i = 0; i < samples.length; i++) {
    sum += samples[i] * samples[i];
  }
  return sum;
}

function assertCleanAudio(buf: Float64Array): void {
  for (let i = 0; i < buf.length; i++) {
    const s = buf[i];
    assert.ok(Number.isFinite(s), `non-finite sample at ${i}: ${s}`);
    assert.ok(s >= -1.0 && s <= 1.0, `sample out of [-1, 1] at ${i}: ${s}`);
    assert.ok(s === 0.0 || Math.abs(s) >= SUBNORMAL_THRESHOLD, `subnormal at ${i}: ${s}`);
    assert.ok(!Object.is(s, -0.0), `negative zero at ${i}`);
  }
}

describe("IND04 Indian Percussion Physical Models & Bol/Tala Engine", () => {
  it("Modal primitives: SplitMix64, ModalResonator, ModalBank, HelmholtzCavity, StrikeExcitation", () => {
    const rngA = new SplitMix64(12345n);
    const rngB = new SplitMix64(12345);
    for (let i = 0; i < 16; i++) {
      assert.equal(rngA.nextU64(), rngB.nextU64());
    }
    const rngClone = rngA.clone();
    assert.equal(rngA.nextBipolar(), rngClone.nextBipolar());

    const spec = validateModeSpec({ ratio: 2.0, gain: 0.75, decaySeconds: 0.3 });
    assert.equal(spec.ratio, 2.0);
    assert.ok(Object.isFrozen(spec));

    const res = new ModalResonator(48_000, 220, 0.25, 1.0);
    assert.equal(res.baseFreqHz, 220);
    assert.equal(res.baseDecaySeconds, 0.25);
    assert.equal(res.gain, 1.0);
    assert.equal(res.weight, 1.0);
    assert.ok(res.poleRadius < 1.0);
    assert.ok(res.process(1.0) !== 0.0);
    res.modulate(48_000, 1.5, 0.8);
    assert.ok(Math.abs(res.currentFreqHz - 330) < 1e-9);
    res.setWeight(0.5);
    assert.equal(res.weight, 0.5);
    const resClone = res.clone();
    assert.equal(resClone.process(0.1), res.process(0.1));
    res.reset();
    assert.equal(res.process(0.0), 0.0);

    const bank = ModalBank.fromSpecs(48_000, 200, [
      { ratio: 1.0, gain: 1.0, decaySeconds: 0.4 },
      { ratio: 2.0, gain: 0.5, decaySeconds: 0.2 },
    ]);
    assert.equal(bank.sampleRateHz, 48_000);
    assert.equal(bank.length, 2);
    assert.equal(bank.isEmpty, false);
    assert.ok(bank.modes().length === 2);
    assert.ok(bank.maxPoleRadius() < 1.0);
    bank.applyModulation(120, 0.9);
    bank.configureStroke(new Float64Array([1.0, 0.8]), 0.95);
    bank.configureStroke([0.9, 0.7], 1.0);
    assert.ok(bank.processSample(0.5) !== 0.0);
    const bankClone = bank.clone();
    assert.equal(bankClone.processSample(0.1), bank.processSample(0.1));
    bank.reset();
    assert.equal(bank.processSample(0.0), 0.0);

    const cav = new HelmholtzCavity(48_000, 120, 0.4, 0.5, 0.8);
    assert.equal(cav.sampleRateHz, 48_000);
    assert.equal(cav.coupling, 0.5);
    assert.equal(cav.radiationGain, 0.8);
    assert.equal(cav.currentFreqHz, 120);
    assert.ok(cav.poleRadius < 1.0);
    assert.ok(cav.processSample(0.5) !== 0.0);
    assert.ok(cav.membraneFeedback() !== 0.0);
    cav.modulate(1.1, 0.9);
    const cavClone = cav.clone();
    assert.equal(cavClone.processCoupled(0.2, 0.3), cav.processCoupled(0.2, 0.3));
    cav.reset();
    assert.equal(cav.membraneFeedback(), 0.0);

    const exc = new StrikeExcitation(48_000, 99n);
    exc.trigger(0.8, 2.0, 0.3, 5.0, 100.0, 0.0, 50.0);
    const [d1, c1] = exc.nextStep();
    assert.ok(Number.isFinite(d1) && Number.isFinite(c1));
    const excClone = exc.clone();
    assert.deepEqual(exc.nextStep(), excClone.nextStep());
    exc.reset();
    assert.deepEqual(exc.nextStep(), [0.0, 0.0]);
    assert.equal(maxDerivedFreqHz(8_000), 3_600);
  });

  it("Tabla Dayan strokes produce distinct finite responses and open Tun outlasts damped Te", () => {
    const sr = 48_000.0;
    const naDrum = new Dayan(sr, defaultDayanConfig());
    const teDrum = new Dayan(sr, defaultDayanConfig());
    const tunDrum = new Dayan(sr, defaultDayanConfig());

    assert.equal(naDrum.sampleRateHz, sr);
    naDrum.trigger(DayanStroke.Na, 0.9);
    teDrum.trigger(DayanStroke.Te, 0.9);
    tunDrum.trigger(DayanStroke.Tun, 0.9);

    const naBuf = new Float64Array(2_400);
    const teBuf = new Float64Array(2_400);
    const tunBuf = new Float64Array(2_400);
    naDrum.renderBlock(naBuf);
    teDrum.renderBlock(teBuf);
    tunDrum.renderBlock(tunBuf);

    assertCleanAudio(naBuf);
    assertCleanAudio(teBuf);
    assertCleanAudio(tunBuf);

    const tailTe = energy(teBuf.subarray(1_200));
    const tailTun = energy(tunBuf.subarray(1_200));
    assert.ok(tailTun > tailTe * 4.0);
    assert.ok(energy(naBuf) > 1.0);
    assert.ok(naDrum.maxPoleRadius() < 1.0);

    for (const s of Object.values(DayanStroke)) {
      naDrum.trigger(s, 0.8);
      const b = new Float64Array(512);
      naDrum.renderBlock(b);
      assertCleanAudio(b);
    }
    naDrum.reset();
    const silence = new Float64Array(64);
    naDrum.renderBlock(silence);
    assert.equal(energy(silence), 0.0);
  });

  it("Tabla Bayan heel pressure and compound Tabla strokes synthesize cleanly", () => {
    const sr = 48_000.0;
    const bayanLo = new Bayan(sr, { ...defaultBayanConfig(), heelPressure: 0.0 });
    const bayanHi = new Bayan(sr, { ...defaultBayanConfig(), heelPressure: 0.95 });

    bayanLo.trigger(BayanStroke.Ge, 0.9);
    bayanHi.trigger(BayanStroke.Ge, 0.9);

    const loBuf = new Float64Array(2_048);
    const hiBuf = new Float64Array(2_048);
    bayanLo.renderBlock(loBuf);
    bayanHi.renderBlock(hiBuf);
    assertCleanAudio(loBuf);
    assertCleanAudio(hiBuf);

    let diff = 0.0;
    for (let i = 0; i < loBuf.length; i++) {
      diff += Math.abs(loBuf[i] - hiBuf[i]);
    }
    assert.ok(diff > 5.0);

    for (const s of Object.values(BayanStroke)) {
      bayanLo.trigger(s, 0.85);
      const b = new Float64Array(512);
      bayanLo.renderBlock(b);
      assertCleanAudio(b);
    }
    bayanLo.setHeelPressure(0.5);
    bayanLo.reset();

    const tabla = new Tabla(sr, defaultTablaConfig());
    assert.equal(tabla.sampleRateHz, sr);
    tabla.setHeelPressure(0.4);
    for (const stroke of [
      TablaStroke.Dha,
      TablaStroke.Dhin,
      TablaStroke.Tit,
      TablaStroke.Tirakit,
      TablaStroke.dayan(DayanStroke.Tin),
      TablaStroke.bayan(BayanStroke.Kat),
    ]) {
      tabla.trigger(stroke, 0.85);
      const block = new Float64Array(2_048);
      tabla.renderBlock(block);
      assert.ok(energy(block) > 0.1);
      assertCleanAudio(block);
    }
    assert.ok(tabla.maxPoleRadius() < 1.0);
    tabla.reset();
    const zeroBuf = new Float64Array(64);
    tabla.renderBlock(zeroBuf);
    assert.equal(energy(zeroBuf), 0.0);
  });

  it("Mridangam, Pakhawaj, Ghatam, Kanjira, and Dholak synthesize all strokes cleanly", () => {
    const sr = 44_100.0;

    const mridangam = new Mridangam(sr, defaultMridangamConfig());
    assert.equal(mridangam.sampleRateHz, sr);
    mridangam.setGumkiPressure(0.6);
    for (const s of Object.values(MridangamStroke)) {
      mridangam.trigger(s, 0.85);
      const buf = new Float64Array(1_024);
      mridangam.renderBlock(buf);
      assert.ok(energy(buf) > 0.05);
      assertCleanAudio(buf);
    }
    assert.ok(mridangam.maxPoleRadius() < 1.0);
    mridangam.reset();

    const pakhawaj = new Pakhawaj(sr, defaultPakhawajConfig());
    assert.equal(pakhawaj.sampleRateHz, sr);
    pakhawaj.setGumkiPressure(0.5);
    for (const s of Object.values(PakhawajStroke)) {
      pakhawaj.trigger(s, 0.85);
      const buf = new Float64Array(1_024);
      pakhawaj.renderBlock(buf);
      assert.ok(energy(buf) > 0.05);
      assertCleanAudio(buf);
    }
    assert.ok(pakhawaj.maxPoleRadius() < 1.0);
    pakhawaj.reset();

    const ghatam = new Ghatam(sr, defaultGhatamConfig());
    assert.equal(ghatam.sampleRateHz, sr);
    ghatam.setGumkiPressure(0.7);
    for (const s of Object.values(GhatamStroke)) {
      ghatam.trigger(s, 0.85);
      const buf = new Float64Array(1_024);
      ghatam.renderBlock(buf);
      assert.ok(energy(buf) > 0.05);
      assertCleanAudio(buf);
    }
    assert.ok(ghatam.maxPoleRadius() < 1.0);
    ghatam.reset();

    const kanjira = new Kanjira(sr, defaultKanjiraConfig());
    assert.equal(kanjira.sampleRateHz, sr);
    kanjira.setPitchBend(0.8);
    for (const s of Object.values(KanjiraStroke)) {
      kanjira.trigger(s, 0.85);
      const buf = new Float64Array(1_024);
      kanjira.renderBlock(buf);
      assert.ok(energy(buf) > 0.05);
      assertCleanAudio(buf);
    }
    assert.ok(kanjira.maxPoleRadius() < 1.0);
    kanjira.reset();

    const dholak = new Dholak(sr, defaultDholakConfig());
    assert.equal(dholak.sampleRateHz, sr);
    dholak.setBassBend(0.6);
    for (const s of Object.values(DholakStroke)) {
      dholak.trigger(s, 0.85);
      const buf = new Float64Array(1_024);
      dholak.renderBlock(buf);
      assert.ok(energy(buf) > 0.05);
      assertCleanAudio(buf);
    }
    assert.ok(dholak.maxPoleRadius() < 1.0);
    dholak.reset();
  });

  it("Bol parser (string & Uint8Array) and TalaRenderer Teental & subdivisions", () => {
    const notation = "Dha Dhin Dhin Dha | Dha Tin Tin Ta | [Ti Ra Ki Ta] - Ta Ki Ta";
    const seq = parseBols(notation);
    assert.equal(seq.totalBeats, 13);
    assert.equal(seq.events.length, 16);
    assert.equal(seq.events[4].vibhagStart, true);
    assert.ok(Math.abs(seq.events[8].beatDuration - 0.25) < 1e-12);
    assert.ok(Math.abs(seq.events[9].beatOffset - 8.25) < 1e-12);
    assert.equal(seq.events[12].bol, Bol.Rest);

    // Uint8Array input parity
    const bytes = new Uint8Array(notation.length);
    for (let i = 0; i < notation.length; i++) bytes[i] = notation.charCodeAt(i);
    const seqBytes = parseBols(bytes);
    assert.deepEqual(seqBytes, seq);

    // Case-insensitive parseBolToken
    assert.equal(parseBolToken("DHA"), Bol.Dha);
    assert.equal(parseBolToken("."), Bol.Rest);
    assert.equal(parseBolToken("-"), Bol.Rest);
    assert.equal(parseBolToken("TiRaKiT"), Bol.Tirakit);

    const sr = 48_000.0;
    const inst1 = PercussionInstrument.tablaDefault(sr);
    const inst2 = PercussionInstrument.tablaDefault(sr);
    const r1 = new TalaRenderer(sr, 120.0, "Dha Dhin Dhin Dha | Dha Tin Tin Ta", true, inst1);
    const r2 = new TalaRenderer(sr, 120.0, bytes.subarray(0, 36), true, inst2);
    assert.equal(r1.sampleRateHz, sr);
    assert.equal(r1.tempoBpm, 120.0);
    assert.equal(r1.looping, true);
    assert.equal(r1.cycleSamples, 8 * 24_000);
    assert.equal(r1.sequence.totalBeats, 8);
    assert.ok(r1.maxPoleRadius() < 1.0);

    const out1 = new Float64Array(4_096);
    const out2 = new Float64Array(4_096);
    r1.renderBlock(out1);
    r2.renderBlock(out2);
    assert.deepEqual(out1, out2);
    assert.ok(energy(out1) > 1.0);

    for (let i = 0; i < 40; i++) {
      r1.renderBlock(out1);
      assertCleanAudio(out1);
    }

    r1.setTempoBpm(180.0);
    assert.equal(r1.tempoBpm, 180.0);
    r1.loadBols("Dha Ge Na Tin");
    assert.equal(r1.sequence.totalBeats, 4);
    r1.reset();
  });

  it("Empty Bol sequence renders silence and all PercussionInstrument wrappers work", () => {
    const seq = parseBols("   | ,  ");
    assert.equal(seq.totalBeats, 0);
    assert.equal(seq.events.length, 0);

    const sr = 48_000.0;
    const inst = PercussionInstrument.ghatamDefault(sr);
    const renderer = new TalaRenderer(sr, 100.0, "", true, inst);
    const buf = new Float64Array(512).fill(1.0);
    renderer.renderBlock(buf);
    assert.ok(buf.every((s) => s === 0.0));

    // All factory & wrapper constructors + all Bol triggers
    const wrappers = [
      PercussionInstrument.fromTabla(new Tabla(sr)),
      PercussionInstrument.fromMridangam(new Mridangam(sr)),
      PercussionInstrument.fromPakhawaj(new Pakhawaj(sr)),
      PercussionInstrument.fromGhatam(new Ghatam(sr)),
      PercussionInstrument.fromKanjira(new Kanjira(sr)),
      PercussionInstrument.fromDholak(new Dholak(sr)),
    ];
    const kinds = [
      InstrumentKind.Tabla,
      InstrumentKind.Mridangam,
      InstrumentKind.Pakhawaj,
      InstrumentKind.Ghatam,
      InstrumentKind.Kanjira,
      InstrumentKind.Dholak,
    ];
    const allBols = Object.values(Bol);
    for (let i = 0; i < wrappers.length; i++) {
      const w = wrappers[i];
      assert.equal(w.kind, kinds[i]);
      assert.equal(w.sampleRateHz, sr);
      for (const b of allBols) {
        w.triggerBol(b, 0.8);
      }
      const block = new Float64Array(256);
      w.renderBlock(block);
      assertCleanAudio(block);
      assert.ok(w.maxPoleRadius() < 1.0);
      w.reset();
    }
  });
});

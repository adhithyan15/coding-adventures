import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  AngaKind,
  AngaKindType,
  BeatMarker,
  BeatMarkerKind,
  CANONICAL_RAGAS,
  CANONICAL_TALAS,
  CHAKRA_NAMES,
  CurvePoint,
  DEFAULT_MPE_BEND_RANGE_SEMITONES,
  DEFAULT_SA_HZ,
  Layakari,
  Laya,
  MELAKARTA_COUNT,
  MELAKARTA_NAMES,
  MIDI_PITCH_BEND_CENTER,
  MIDI_PITCH_BEND_MAX,
  MeendKind,
  MelakartaSwaras,
  MpeEvent,
  MpeEventKind,
  PitchBend14,
  Raga,
  RagaId,
  RationalRatio,
  SHRUTI_COUNT,
  SHRUTI_TABLE,
  SclPitch,
  SclPitchKind,
  Swara,
  SwaraStep,
  THAAT_COUNT,
  THAAT_TABLE,
  Tala,
  TalaDivision,
  TalaId,
  Thaat,
  TihaiPlan,
  Tradition,
  configureLowerZone,
  curvePitchCentsToFloat64,
  encodeMidiMessages,
  export22ShrutiScl,
  exportOrnamentNote,
  findRagaByName,
  findTihaiCandidates,
  gcdU128,
  gcdU64,
  generateAndolanCurve,
  generateGamakaCurve,
  generateKanSwarCurve,
  generateMeendCurve,
  getRaga,
  getTala,
  isFloat64Array,
  isUint8Array,
  layaDefaultBpm,
  layakariRatio,
  melakartaInfo,
  melakartaSwaras,
  mpePitchBend14bit,
  mpePitchBend14bitF64,
  mpePitchBend14bitRecord,
  parseScl,
  shrutiFrequencyHz,
  shrutiInfo,
  shrutiRatio,
  swaraDefaultShrutiIndex,
  swaraSymbol,
  thaatInfo,
  tihaiSolve,
} from "../src/index.js";

describe("IND01 Indian Classical Music Theory Unit Tests", () => {
  it("22-Shruti table is strictly ascending, reduced, and supports exact rational arithmetic", () => {
    assert.equal(SHRUTI_TABLE.length, SHRUTI_COUNT);
    assert.equal(gcdU64(54, 24), 6n);
    assert.equal(gcdU64(0, 15), 15n);
    assert.equal(gcdU128(108n, 48n), 12n);

    for (let i = 0; i < SHRUTI_COUNT; i++) {
      const info = shrutiInfo(i);
      assert.equal(info.index, i);
      assert.equal(info.name, SHRUTI_TABLE[i].name);
      assert.equal(info.swaraSymbol, SHRUTI_TABLE[i].swaraSymbol);
      assert.equal(gcdU64(info.ratio.num, info.ratio.den), 1n);
      assert.ok(info.ratio.num >= info.ratio.den);
      assert.ok(info.ratio.num < 2n * info.ratio.den);
      if (i > 0) {
        assert.equal(SHRUTI_TABLE[i - 1].ratio.compareTo(info.ratio), -1);
        assert.equal(info.ratio.compareTo(SHRUTI_TABLE[i - 1].ratio), 1);
      }
      assert.equal(info.ratio.compareTo(info.ratio), 0);
      assert.ok(shrutiRatio(i).equals(info.ratio));
    }

    const g = RationalRatio.create(5, 4);
    const p = new RationalRatio(3, 2);
    assert.equal(p.toString(), "3/2");
    assert.ok(g.checkedMul(p).equals(new RationalRatio(15, 8)));
    assert.ok(p.checkedDiv(g).equals(new RationalRatio(6, 5)));
    assert.ok(new RationalRatio(9, 4).normalizeToOctave().equals(new RationalRatio(9, 8)));
    assert.ok(new RationalRatio(3, 8).normalizeToOctave().equals(new RationalRatio(3, 2)));
    assert.ok(Math.abs(new RationalRatio(3, 2).toCents() - 701.955) < 0.001);

    assert.ok(Math.abs(shrutiFrequencyHz(13, 240.0, 0) - 360.0) < 1e-12);
    assert.ok(Math.abs(shrutiFrequencyHz(0, 240.0, 1) - 480.0) < 1e-12);
    assert.ok(Math.abs(shrutiFrequencyHz(0, DEFAULT_SA_HZ, 0) - DEFAULT_SA_HZ) < 1e-12);
  });

  it("Scala .scl parser handles round-trip 22-Shruti, cents, ratios, and period wrapping", () => {
    const sclText = export22ShrutiScl();
    const scale = parseScl(sclText);
    assert.equal(scale.description, "22-Shruti");
    assert.equal(scale.degreeCount, 22);
    assert.equal(scale.degrees.length, 22);
    assert.ok(scale.degrees[0].equals(SclPitch.ratio(new RationalRatio(256, 243))));
    assert.ok(scale.degrees[21].equals(SclPitch.ratio(new RationalRatio(2, 1))));
    assert.ok(Math.abs(scale.frequencyForDegree(240.0, 13) - 360.0) < 1e-10);
    assert.ok(Math.abs(scale.frequencyForDegree(240.0, 22) - 480.0) < 1e-10);
    assert.ok(Math.abs(scale.frequencyForDegree(240.0, -22) - 120.0) < 1e-10);
    assert.ok(Math.abs(scale.frequencyForDegree(240.0, 0) - 240.0) < 1e-10);

    const mixedDoc = "! 12-TET\r\n12-tone equal\r\n3\r\n100.0 ! m2\r\n200.\r\n2\r\n\r\n";
    const mixed = parseScl(mixedDoc);
    assert.equal(mixed.degrees[0].kind, SclPitchKind.Cents);
    assert.equal(mixed.degrees[0].cents, 100.0);
    assert.equal(mixed.degrees[0].toCents(), 100.0);
    assert.equal(mixed.degrees[1].cents, 200.0);
    assert.equal(mixed.degrees[2].kind, SclPitchKind.Ratio);
    assert.ok(mixed.degrees[2].ratio!.equals(new RationalRatio(2, 1)));
    assert.ok(Math.abs(mixed.degrees[0].toMultiplier() - 2 ** (100 / 1200)) < 1e-12);
    assert.ok(Math.abs(mixed.periodMultiplier() - 2.0) < 1e-12);

    const longDesc = `${"A".repeat(600)}\n0\n`;
    const zeroDeg = parseScl(longDesc);
    assert.equal(zeroDeg.degreeCount, 0);
    assert.equal(zeroDeg.description.length, 512);
    assert.equal(zeroDeg.periodMultiplier(), 2.0);
    assert.equal(zeroDeg.frequencyForDegree(240.0, 0), 240.0);
  });

  it("10 Thaats, 72 Melakartas, and 17 canonical Ragas resolve with full parity", () => {
    assert.equal(THAAT_TABLE.length, THAAT_COUNT);
    assert.equal(CHAKRA_NAMES.length, 12);
    assert.equal(MELAKARTA_NAMES.length, MELAKARTA_COUNT);
    assert.equal(CANONICAL_RAGAS.length, 17);

    const kalyan = thaatInfo(Thaat.Kalyan);
    assert.equal(kalyan.name, "Kalyan");
    assert.equal(kalyan.swaras.length, 7);
    assert.deepEqual(kalyan.shrutiIndices, [0, 4, 7, 11, 13, 16, 20]);
    assert.equal(swaraSymbol(Swara.TivraMa), "M'");
    assert.equal(swaraDefaultShrutiIndex(Swara.Pa), 13);

    const seenNames = new Set<string>();
    for (let num = 1; num <= MELAKARTA_COUNT; num++) {
      const info = melakartaInfo(num);
      assert.equal(info.number, num);
      assert.ok(!seenNames.has(info.name));
      seenNames.add(info.name);
      assert.ok(info.chakraIndex >= 1 && info.chakraIndex <= 12);
      assert.equal(info.chakraName, CHAKRA_NAMES[info.chakraIndex - 1]);
      assert.ok(info.swaras.r >= 1 && info.swaras.r <= info.swaras.g && info.swaras.g <= 3);
      assert.ok(info.swaras.m === 1 || info.swaras.m === 2);
      assert.ok(info.swaras.d >= 1 && info.swaras.d <= info.swaras.n && info.swaras.n <= 3);
      for (const sh of info.shrutiIndices) {
        assert.ok(sh >= 0 && sh < SHRUTI_COUNT);
      }
    }

    const m29 = melakartaSwaras(29);
    assert.ok(m29.equals(new MelakartaSwaras(2, 3, 1, 2, 3)));
    assert.equal(melakartaInfo(29).name, "Dheerasankarabharanam");
    assert.equal(melakartaInfo(65).name, "Mechakalyani");
    assert.ok(melakartaSwaras(1).equals(new MelakartaSwaras(1, 1, 1, 1, 1)));
    assert.ok(melakartaSwaras(72).equals(new MelakartaSwaras(3, 3, 2, 3, 3)));

    for (const raga of CANONICAL_RAGAS) {
      assert.ok(raga.aroha.length > 0);
      assert.ok(raga.avaroha.length > 0);
      assert.ok(raga.pakad.length > 0);
      assert.ok(raga.praahara.length > 0);
      assert.equal(getRaga(raga.id).name, raga.name);
      const arohaHz = raga.arohaFrequenciesHz(DEFAULT_SA_HZ);
      const avarohaHz = raga.avarohaFrequenciesHz(DEFAULT_SA_HZ);
      assert.equal(arohaHz.length, raga.aroha.length);
      assert.equal(avarohaHz.length, raga.avaroha.length);
      assert.ok(arohaHz.every((f) => Number.isFinite(f) && f > 0));
      assert.ok(avarohaHz.every((f) => Number.isFinite(f) && f > 0));
    }

    const darbari = findRagaByName("  darbari kanada ");
    assert.equal(darbari.id, RagaId.DarbariKanada);
    assert.equal(darbari.tradition, Tradition.Hindustani);
    assert.equal(darbari.thaat, Thaat.Asavari);
    assert.equal(darbari.melakarta, 20);
    assert.equal(darbari.vadi, Swara.ShuddhaRe);
    assert.equal(darbari.samvadi, Swara.Pa);
    assert.ok(darbari.aroha[0].ratio().equals(new RationalRatio(1, 1)));
    assert.equal(getRaga(RagaId.Malkauns).melakarta, null);
  });

  it("12 canonical Talas, Laya/Layakari, and deterministic Tihai solver work as specified", () => {
    assert.equal(CANONICAL_TALAS.length, 12);
    for (const tala of CANONICAL_TALAS) {
      const sum = tala.divisions.reduce((acc, d) => acc + d.beats, 0);
      assert.equal(sum, tala.totalBeats);
      assert.equal(tala.beatMarkers().length, tala.totalBeats);
      assert.equal(getTala(tala.id).name, tala.name);
    }

    const teental = getTala(TalaId.Teental);
    assert.equal(teental.totalBeats, 16);
    assert.ok(teental.beatMarkers()[0].equals(BeatMarker.Sam));
    assert.ok(teental.beatMarkers()[4].equals(BeatMarker.tali(2)));
    assert.ok(teental.beatMarkers()[8].equals(BeatMarker.Khali));
    assert.ok(teental.beatMarkers()[1].equals(BeatMarker.Beat));
    assert.equal(teental.divisions[0].anga.equals(AngaKind.Vibhag), true);
    assert.equal(getTala(TalaId.AdiTala).divisions[0].anga.kind, AngaKindType.Laghu);
    assert.equal(getTala(TalaId.AdiTala).divisions[0].anga.jatiBeats, 4);
    assert.equal(getTala(TalaId.Rupak).beatMarkers()[0].kind, BeatMarkerKind.Khali);

    assert.equal(layaDefaultBpm(Laya.Vilambit), 45.0);
    assert.equal(layaDefaultBpm(Laya.Madhya), 100.0);
    assert.equal(layaDefaultBpm(Laya.Drut), 200.0);
    assert.ok(layakariRatio(Layakari.Aadi).equals(new RationalRatio(3, 2)));
    assert.ok(Math.abs(teental.cycleDurationSeconds(120.0, Layakari.Barabar) - 8.0) < 1e-12);
    assert.ok(Math.abs(teental.cycleDurationSeconds(120.0, Layakari.Dugun) - 4.0) < 1e-12);

    const plan = tihaiSolve(16, 5, 1);
    assert.ok(plan.equals(new TihaiPlan(17, 2, 15)));
    assert.equal((plan.startBeat + plan.totalSpan) % 16, 0);

    const exact = tihaiSolve(16n, 4n, 2n);
    assert.equal(exact.totalSpan, 16);
    assert.equal(exact.cyclesSpanned, 1);
    assert.equal(exact.startBeat, 0);

    for (const beats of [3, 5, 6, 7, 8, 10, 12, 14, 16]) {
      const cands = findTihaiCandidates(beats, 2, 4, true);
      assert.ok(cands.length > 0);
      for (const c of cands) {
        assert.equal(c.plan.startBeat, 0);
        assert.equal((c.plan.startBeat + c.plan.totalSpan) % beats, 0);
        assert.equal(c.plan.totalSpan, 3 * c.phraseBeats + 2 * c.gapBeats);
      }
    }
    const allCands = findTihaiCandidates(16, 2, 2, false);
    assert.ok(allCands.some((c) => c.plan.startBeat !== 0));
  });

  it("Ornament curves and MPE exporter produce exact Float64Array / Uint8Array output", () => {
    const meendLin = generateMeendCurve(0.0, 200.0, 0.5, 5, MeendKind.Linear);
    assert.equal(meendLin.length, 5);
    assert.equal(meendLin[0].pitchCents, 0.0);
    assert.equal(meendLin[4].pitchCents, 200.0);

    const meendCos = generateMeendCurve(0.0, 203.91, 0.5, 64, MeendKind.SmoothCosine);
    assert.ok(Math.abs(meendCos[0].pitchCents) < 1e-12);
    assert.ok(Math.abs(meendCos[63].pitchCents - 203.91) < 1e-9);

    const meendQuad = generateMeendCurve(0.0, 100.0, 0.5, 1, MeendKind.EasedQuadratic);
    assert.equal(meendQuad.length, 1);
    assert.equal(meendQuad[0].timeSeconds, 0.0);

    const gamaka = generateGamakaCurve(0.0, 100.0, 6.0, 0.5, 16);
    assert.equal(gamaka.length, 16);
    const andolan = generateAndolanCurve(0.0, 40.0, 2.0, 0.5, 16);
    assert.equal(andolan.length, 16);
    const kan = generateKanSwarCurve(386.31, 203.91, 0.2, 0.4, 32);
    assert.ok(Math.abs(kan[0].pitchCents - 386.31) < 1e-9);
    assert.ok(Math.abs(kan[31].pitchCents - 203.91) < 1e-9);

    const centsArr = curvePitchCentsToFloat64(meendCos);
    assert.ok(isFloat64Array(centsArr));
    assert.equal(centsArr.length, 64);

    assert.equal(mpePitchBend14bit(0, 48), MIDI_PITCH_BEND_CENTER);
    assert.equal(mpePitchBend14bit(4800, 48), MIDI_PITCH_BEND_MAX);
    assert.equal(mpePitchBend14bit(-4800, 48), 0);
    assert.ok(mpePitchBend14bitRecord(0, 48).equals(new PitchBend14(8192)));
    assert.equal(mpePitchBend14bitF64(-4800.0, 48), 0);

    const zoneEvents = configureLowerZone(4, DEFAULT_MPE_BEND_RANGE_SEMITONES);
    assert.equal(zoneEvents.length, 6);
    assert.equal(zoneEvents[0].kind, MpeEventKind.MpeConfiguration);
    assert.equal(zoneEvents[0].masterChannel, 0);
    assert.equal(zoneEvents[0].memberChannels, 4);
    assert.equal(zoneEvents[2].kind, MpeEventKind.RpnPitchBendRange);
    assert.equal(zoneEvents[2].semitones, 48);
    assert.equal(zoneEvents[2].cents, 0);

    const noteEvents = exportOrnamentNote(1, 60, 100, meendCos.slice(0, 8), 48);
    assert.equal(noteEvents.length, 2 + 8 * 3 + 1);
    assert.equal(noteEvents[1].kind, MpeEventKind.NoteOn);
    assert.equal(noteEvents[1].note, 60);
    assert.equal(noteEvents[1].velocity, 100);
    assert.equal(noteEvents[noteEvents.length - 1].kind, MpeEventKind.NoteOff);

    const allEvents = [...zoneEvents, ...noteEvents];
    const midiBytes = encodeMidiMessages(allEvents);
    assert.ok(isUint8Array(midiBytes));
    assert.equal(midiBytes[0], 0xb0);
    assert.deepEqual([...midiBytes.slice(midiBytes.length - 3)], [0x81, 60, 0]);
  });

  it("MpeEvent, CurvePoint, TalaDivision, and Raga equality/getters work cleanly", () => {
    const pt = new CurvePoint(0.1, 50.0, 64, 80);
    assert.ok(pt.equals(new CurvePoint(0.1, 50.0, 64, 80)));
    assert.ok(!pt.equals(null));

    const ev = MpeEvent.slideCc74(2, 77);
    assert.equal(ev.value, 77);
    assert.ok(ev.equals(MpeEvent.slideCc74(2, 77)));
    assert.ok(!ev.equals(MpeEvent.channelPressure(2, 77)));

    const div = new TalaDivision(4, BeatMarker.Sam, AngaKind.Vibhag);
    assert.equal(div.beats, 4);
    assert.ok(div.startMarker.equals(BeatMarker.Sam));
    assert.ok(div.anga.equals(AngaKind.Vibhag));

    const customRaga = new Raga({
      id: RagaId.Yaman,
      name: "CustomYaman",
      tradition: Tradition.Hindustani,
      thaat: Thaat.Kalyan,
      melakarta: 65,
      aroha: [new SwaraStep(Swara.Sa, 0, 0)],
      avaroha: [new SwaraStep(Swara.Sa, 0, 0)],
      vadi: Swara.ShuddhaGa,
      samvadi: Swara.ShuddhaNi,
      pakad: [new SwaraStep(Swara.Sa, 0, 0)],
      praahara: "Night",
    });
    assert.equal(customRaga.name, "CustomYaman");
  });
});

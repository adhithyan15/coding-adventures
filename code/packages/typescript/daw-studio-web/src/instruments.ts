/**
 * Unified 18-instrument studio rack composing:
 * - Western synths: `synth-subtractive`, `synth-fm-wavetable`, `synth-physical-granular`
 * - Indian classical theory & microtonality: `indian-music-theory`, `midi-core`
 * - Indian plucked & drone: `indian-plucked-drone` (`Tanpura`, `Sitar`, `Sarod`, `Veena`, `Santoor`)
 * - Indian wind, reed & bowed: `indian-wind-bowed-reed` (`Bansuri`, `Shehnai`, `Harmonium`, `Sarangi`)
 * - Indian percussion & *Bol* strokes: `indian-percussion` (`Tabla`, `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, `Dholak`)
 */

import { OnePoleSmoother } from "@coding-adventures/daw-envelope-lfo";
import {
  DEFAULT_SA_HZ,
  RagaId,
  getRaga,
  shrutiFrequencyHz,
} from "@coding-adventures/indian-music-theory";
import {
  Bol,
  PercussionInstrument,
} from "@coding-adventures/indian-percussion";
import {
  SantoorSynth,
  SarodSynth,
  SitarSynth,
  TanpuraSynth,
  VeenaSynth,
  VeenaVariant,
  defaultSarodConfig,
  defaultTanpuraConfig,
  defaultVeenaConfig,
  standard10CoursesSantoorConfig,
  yaman11SitarConfig,
} from "@coding-adventures/indian-plucked-drone";
import {
  Bansuri,
  Harmonium,
  Sarangi,
  Shehnai,
  TuningSystem,
  defaultBansuriConfig,
  defaultHarmoniumConfig,
  defaultSarangiConfig,
  defaultShehnaiConfig,
} from "@coding-adventures/indian-wind-bowed-reed";
import {
  DEFAULT_MPE_BEND_RANGE_SEMITONES,
  mpeNoteFrequencyHz,
  semitonesToPitchBend14,
} from "@coding-adventures/midi-core";
import {
  FmWavetableSynth,
  defaultSynthConfig,
} from "@coding-adventures/synth-fm-wavetable";
import {
  GranularSynth,
  KarplusStrongString,
  ModalResonator,
  defaultGranularConfig,
  defaultKarplusStrongConfig,
  type ModalMode,
} from "@coding-adventures/synth-physical-granular";
import {
  SubtractiveSynth,
  defaultSubtractiveSynthConfig,
} from "@coding-adventures/synth-subtractive";

import { SUB_BLOCK_FRAMES } from "./constants.js";
import { clampUnitOutput, flushDenormal, validateSessionSampleRate } from "./errors.js";
import { InstrumentKind, validateInstrumentKind } from "./types.js";

const PERCUSSION_MIDI_BOLS: readonly Bol[] = [
  Bol.Dha,
  Bol.Dhin,
  Bol.Tin,
  Bol.Ta,
  Bol.Na,
  Bol.Ge,
  Bol.Ghe,
  Bol.Ke,
  Bol.Kat,
  Bol.Tun,
  Bol.Chapu,
  Bol.Nam,
];

function clampFreq(hz: number, minHz: number, maxHz: number): number {
  if (!Number.isFinite(hz)) {
    return minHz;
  }
  if (hz < minHz) {
    return minHz;
  }
  if (hz > maxHz) {
    return maxHz;
  }
  return hz;
}

/**
 * Compute frequency in Hertz for a MIDI note + MPE pitch bend in cents using
 * `midi-core`'s exact MPE pitch-bend law (`+/- 48` semitones).
 */
export function midiAndCentsToHz(note: number, pitchBendCents: number): number {
  const clampedNote = Math.max(0, Math.min(127, Math.trunc(note)));
  const clampedSemitones = Math.max(
    -DEFAULT_MPE_BEND_RANGE_SEMITONES,
    Math.min(DEFAULT_MPE_BEND_RANGE_SEMITONES, pitchBendCents / 100.0),
  );
  const bend14 = semitonesToPitchBend14(clampedSemitones, DEFAULT_MPE_BEND_RANGE_SEMITONES);
  return mpeNoteFrequencyHz(clampedNote, bend14, DEFAULT_MPE_BEND_RANGE_SEMITONES, 440.0);
}

/**
 * Compute tonic *Sa* clamped safely for `sampleRateHz` using `indian-music-theory`.
 */
function safeTonicSaHz(sampleRateHz: number): number {
  const raga = getRaga(RagaId.Yaman);
  const baseSa = shrutiFrequencyHz(0, DEFAULT_SA_HZ, raga.aroha.length > 0 ? 0 : 0);
  return clampFreq(baseSa * 0.5, 65.0, sampleRateHz * 0.12);
}

/** Unified stereo instrument adapter wrapping all 18 DAW07 instrument engines. */
export class StudioInstrument {
  readonly kind: InstrumentKind;
  readonly sampleRateHz: number;
  readonly #monoScratch: Float64Array;
  readonly #modalOut: Float64Array;
  readonly #grainLeft: Float64Array;
  readonly #grainRight: Float64Array;
  readonly #pitchSmoother: OnePoleSmoother;

  #subtractive: SubtractiveSynth | null = null;
  #fmWavetable: FmWavetableSynth | null = null;
  #karplus: KarplusStrongString | null = null;
  #modal: ModalResonator | null = null;
  #granular: GranularSynth | null = null;
  #tanpura: TanpuraSynth | null = null;
  #sitar: SitarSynth | null = null;
  #sarod: SarodSynth | null = null;
  #veena: VeenaSynth | null = null;
  #santoor: SantoorSynth | null = null;
  #bansuri: Bansuri | null = null;
  #shehnai: Shehnai | null = null;
  #harmonium: Harmonium | null = null;
  #sarangi: Sarangi | null = null;
  #percussion: PercussionInstrument | null = null;

  #activeCount = 0;
  #lastChannel = 0;
  #lastNote = 60;
  #pluckSeq = 1n;

  constructor(kind: InstrumentKind, sampleRateHz: number) {
    const validKind = validateInstrumentKind(kind);
    const sr = validateSessionSampleRate(sampleRateHz);
    this.kind = validKind;
    this.sampleRateHz = sr;
    this.#monoScratch = new Float64Array(SUB_BLOCK_FRAMES);
    this.#modalOut = new Float64Array(SUB_BLOCK_FRAMES);
    this.#grainLeft = new Float64Array(SUB_BLOCK_FRAMES);
    this.#grainRight = new Float64Array(SUB_BLOCK_FRAMES);
    this.#pitchSmoother = new OnePoleSmoother(sr, 0.005, 0.0);

    const saHz = safeTonicSaHz(sr);

    switch (validKind) {
      case InstrumentKind.Subtractive: {
        this.#subtractive = new SubtractiveSynth(sr, defaultSubtractiveSynthConfig());
        break;
      }
      case InstrumentKind.FmWavetable: {
        this.#fmWavetable = FmWavetableSynth.create(sr, defaultSynthConfig());
        break;
      }
      case InstrumentKind.PhysicalGranular: {
        const ksCfg = {
          ...defaultKarplusStrongConfig(),
          minFrequencyHz: 20.0,
          frequencyHz: Math.min(220.0, sr * 0.4),
        };
        this.#karplus = new KarplusStrongString(sr, ksCfg);
        const nyqCap = sr * 0.42;
        const modes: ModalMode[] = [
          { freqHz: Math.min(220.0, nyqCap), decaySeconds: 0.45, amplitude: 0.45 },
          { freqHz: Math.min(440.0, nyqCap), decaySeconds: 0.35, amplitude: 0.3 },
          { freqHz: Math.min(880.0, nyqCap), decaySeconds: 0.2, amplitude: 0.2 },
        ];
        this.#modal = new ModalResonator(sr, modes);
        const srcLen = 256;
        const grainSource = new Float64Array(srcLen);
        for (let i = 0; i < srcLen; i += 1) {
          grainSource[i] = Math.sin((2.0 * Math.PI * i) / srcLen);
        }
        this.#granular = new GranularSynth(sr, grainSource, {
          ...defaultGranularConfig(),
          densityHz: 0.0,
          gain: 0.5,
        });
        break;
      }
      case InstrumentKind.Tanpura: {
        const tanpura = new TanpuraSynth(sr, defaultTanpuraConfig(saHz));
        tanpura.setAutoCycle(false);
        this.#tanpura = tanpura;
        break;
      }
      case InstrumentKind.Sitar: {
        this.#sitar = new SitarSynth(sr, yaman11SitarConfig(saHz));
        break;
      }
      case InstrumentKind.Sarod: {
        this.#sarod = new SarodSynth(sr, defaultSarodConfig(saHz));
        break;
      }
      case InstrumentKind.Veena: {
        this.#veena = new VeenaSynth(sr, defaultVeenaConfig(VeenaVariant.Saraswati, saHz));
        break;
      }
      case InstrumentKind.Santoor: {
        this.#santoor = new SantoorSynth(sr, standard10CoursesSantoorConfig(saHz));
        break;
      }
      case InstrumentKind.Bansuri: {
        const bansuri = new Bansuri(defaultBansuriConfig(sr));
        bansuri.setBreathPressure(0.0);
        this.#bansuri = bansuri;
        break;
      }
      case InstrumentKind.Shehnai: {
        const shehnai = new Shehnai(defaultShehnaiConfig(sr));
        shehnai.setBreathPressure(0.0);
        this.#shehnai = shehnai;
        break;
      }
      case InstrumentKind.Harmonium: {
        const harm = new Harmonium(defaultHarmoniumConfig(sr));
        harm.setTuning(TuningSystem.TwelveTet);
        this.#harmonium = harm;
        break;
      }
      case InstrumentKind.Sarangi: {
        const sarangi = new Sarangi(defaultSarangiConfig(sr));
        sarangi.setBow(0.0, 0.0);
        this.#sarangi = sarangi;
        break;
      }
      case InstrumentKind.Tabla:
        this.#percussion = PercussionInstrument.tablaDefault(sr);
        break;
      case InstrumentKind.Mridangam:
        this.#percussion = PercussionInstrument.mridangamDefault(sr);
        break;
      case InstrumentKind.Pakhawaj:
        this.#percussion = PercussionInstrument.pakhawajDefault(sr);
        break;
      case InstrumentKind.Ghatam:
        this.#percussion = PercussionInstrument.ghatamDefault(sr);
        break;
      case InstrumentKind.Kanjira:
        this.#percussion = PercussionInstrument.kanjiraDefault(sr);
        break;
      case InstrumentKind.Dholak:
        this.#percussion = PercussionInstrument.dholakDefault(sr);
        break;
    }
  }

  /** Trigger a note-on event with normalized velocity `[0, 1]` and pitch bend in cents. */
  noteOn(channel: number, note: number, velocity: number, pitchBendCents = 0.0): void {
    const ch = Math.max(0, Math.min(15, Math.trunc(channel)));
    const n = Math.max(0, Math.min(127, Math.trunc(note)));
    const vel = Math.max(0.0, Math.min(1.0, velocity));
    if (vel === 0.0) {
      this.noteOff(ch, n);
      return;
    }

    this.#activeCount += 1;
    this.#lastChannel = ch;
    this.#lastNote = n;
    this.#pitchSmoother.setTarget(pitchBendCents);

    const rawHz = midiAndCentsToHz(n, pitchBendCents);
    const windHz = clampFreq(rawHz, 20.0, Math.min(this.sampleRateHz * 0.44, 20000.0));
    const stringHz = clampFreq(rawHz, 20.0, Math.min(this.sampleRateHz * 0.44, 12000.0));

    switch (this.kind) {
      case InstrumentKind.Subtractive: {
        this.#subtractive!.setPitchBend(ch, Math.max(-96.0, Math.min(96.0, pitchBendCents / 100.0)));
        this.#subtractive!.noteOn(ch, n, vel);
        break;
      }
      case InstrumentKind.FmWavetable: {
        this.#fmWavetable!.setPitchBend(ch, Math.max(-96.0, Math.min(96.0, pitchBendCents / 100.0)));
        this.#fmWavetable!.noteOn(ch, n, vel);
        break;
      }
      case InstrumentKind.PhysicalGranular: {
        this.#karplus!.setFrequency(windHz, 0.0);
        this.#karplus!.pluck(vel * 0.85, this.#pluckSeq);
        this.#pluckSeq += 1n;
        this.#modal!.strike(vel * 0.25);
        const cfg = this.#granular!.config;
        if (this.#granular!.activeGrainCount < cfg.maxGrains) {
          const ratio = Math.max(0.0625, Math.min(16.0, windHz / 220.0));
          this.#granular!.triggerGrain(0.5, ratio, 0.0, vel * 0.4);
        }
        break;
      }
      case InstrumentKind.Tanpura: {
        this.#tanpura!.setAutoCycle(true);
        this.#tanpura!.triggerNextPluck();
        break;
      }
      case InstrumentKind.Sitar: {
        this.#sitar!.pluckBaj(stringHz, vel, 0.14);
        this.#sitar!.setMeendCents(Math.max(0.0, Math.min(700.0, pitchBendCents)));
        this.#sitar!.strumChikari(vel * 0.35);
        break;
      }
      case InstrumentKind.Sarod: {
        this.#sarod!.pluckBaj(stringHz, vel, 0.015);
        this.#sarod!.setMeendCents(Math.max(-700.0, Math.min(700.0, pitchBendCents)));
        break;
      }
      case InstrumentKind.Veena: {
        this.#veena!.pluckMelody(stringHz, vel);
        this.#veena!.setBaseDeflectionCents(Math.max(0.0, Math.min(700.0, pitchBendCents)));
        break;
      }
      case InstrumentKind.Santoor: {
        const courseIdx = n % this.#santoor!.courseCount;
        this.#santoor!.strikeCourse(courseIdx, vel);
        break;
      }
      case InstrumentKind.Bansuri: {
        this.#bansuri!.setTargetFrequency(windHz);
        this.#bansuri!.setMeendCents(Math.max(-2400.0, Math.min(2400.0, pitchBendCents)));
        this.#bansuri!.setBreathPressure(Math.min(1.5, 0.35 + vel * 0.85));
        break;
      }
      case InstrumentKind.Shehnai: {
        this.#shehnai!.setTargetFrequency(windHz);
        this.#shehnai!.setMeendCents(Math.max(-2400.0, Math.min(2400.0, pitchBendCents)));
        this.#shehnai!.setBreathPressure(Math.min(1.5, 0.35 + vel * 0.9));
        break;
      }
      case InstrumentKind.Harmonium: {
        const degree = ((n % 12) + 12) % 12;
        const octave = Math.max(-3, Math.min(3, Math.floor(n / 12) - 5));
        this.#harmonium!.pumpBellows(0.85);
        this.#harmonium!.setPumpRate(1.25);
        this.#harmonium!.noteOn(degree, octave, vel);
        break;
      }
      case InstrumentKind.Sarangi: {
        this.#sarangi!.setTargetFrequency(windHz);
        this.#sarangi!.setMeendCents(Math.max(-2400.0, Math.min(2400.0, pitchBendCents)));
        this.#sarangi!.setBow(0.45 + vel * 0.75, 0.75 * vel);
        break;
      }
      default: {
        const bol = PERCUSSION_MIDI_BOLS[n % PERCUSSION_MIDI_BOLS.length];
        this.#percussion!.triggerBol(bol, vel);
        break;
      }
    }
  }

  /** Trigger a note-off event. */
  noteOff(channel: number, note: number): void {
    const ch = Math.max(0, Math.min(15, Math.trunc(channel)));
    const n = Math.max(0, Math.min(127, Math.trunc(note)));
    if (this.#activeCount > 0) {
      this.#activeCount -= 1;
    }

    switch (this.kind) {
      case InstrumentKind.Subtractive:
        this.#subtractive!.noteOff(ch, n);
        break;
      case InstrumentKind.FmWavetable:
        this.#fmWavetable!.noteOff(ch, n);
        break;
      case InstrumentKind.Harmonium: {
        const degree = ((n % 12) + 12) % 12;
        const octave = Math.max(-3, Math.min(3, Math.floor(n / 12) - 5));
        this.#harmonium!.noteOff(degree, octave);
        break;
      }
      case InstrumentKind.Bansuri:
        if (this.#activeCount === 0) {
          this.#bansuri!.setBreathPressure(0.0);
        }
        break;
      case InstrumentKind.Shehnai:
        if (this.#activeCount === 0) {
          this.#shehnai!.setBreathPressure(0.0);
        }
        break;
      case InstrumentKind.Sarangi:
        if (this.#activeCount === 0) {
          this.#sarangi!.setBow(0.0, 0.0);
        }
        break;
      case InstrumentKind.Tanpura:
        if (this.#activeCount === 0) {
          this.#tanpura!.setAutoCycle(false);
        }
        break;
      default:
        break;
    }
  }

  /** Trigger a *Bol* percussion stroke directly (no-op on melodic instruments). */
  triggerBol(bol: Bol, velocity: number): void {
    const vel = Math.max(0.0, Math.min(1.0, velocity));
    if (this.#percussion !== null) {
      this.#percussion.triggerBol(bol, vel);
    } else if (bol !== Bol.Rest && vel > 0.0) {
      this.noteOn(this.#lastChannel, this.#lastNote, vel, this.#pitchSmoother.nextSample());
    }
  }

  /** Reset all internal DSP/voice state to silence. */
  reset(): void {
    this.#activeCount = 0;
    this.#pitchSmoother.reset(0.0);
    this.#subtractive?.reset();
    this.#fmWavetable?.reset();
    this.#karplus?.reset();
    this.#modal?.reset();
    this.#granular?.reset();
    if (this.#tanpura !== null) {
      this.#tanpura.reset();
      this.#tanpura.setAutoCycle(false);
    }
    this.#sitar?.reset();
    this.#sarod?.reset();
    this.#veena?.reset();
    this.#santoor?.reset();
    if (this.#bansuri !== null) {
      this.#bansuri.reset();
      this.#bansuri.setBreathPressure(0.0);
    }
    if (this.#shehnai !== null) {
      this.#shehnai.reset();
      this.#shehnai.setBreathPressure(0.0);
    }
    this.#harmonium?.reset();
    if (this.#sarangi !== null) {
      this.#sarangi.reset();
      this.#sarangi.setBow(0.0, 0.0);
    }
    this.#percussion?.reset();
  }

  /**
   * Render `frames` (`1..=SUB_BLOCK_FRAMES`) stereo frames into `left[offset..offset+frames]`
   * and `right[offset..offset+frames]`.
   */
  renderStereoSlice(
    left: Float64Array,
    right: Float64Array,
    offset: number,
    frames: number,
  ): void {
    if (frames <= 0) {
      return;
    }
    const subL = this.#grainLeft.subarray(0, frames);
    const subR = this.#grainRight.subarray(0, frames);
    const mono = this.#monoScratch.subarray(0, frames);

    switch (this.kind) {
      case InstrumentKind.Subtractive: {
        const tmpL = new Float64Array(frames);
        const tmpR = new Float64Array(frames);
        this.#subtractive!.renderBlock(tmpL, tmpR);
        for (let i = 0; i < frames; i += 1) {
          left[offset + i] = clampUnitOutput(tmpL[i]);
          right[offset + i] = clampUnitOutput(tmpR[i]);
        }
        return;
      }
      case InstrumentKind.FmWavetable: {
        const tmpL = new Float64Array(frames);
        const tmpR = new Float64Array(frames);
        this.#fmWavetable!.renderBlock(tmpL, tmpR);
        for (let i = 0; i < frames; i += 1) {
          left[offset + i] = clampUnitOutput(tmpL[i]);
          right[offset + i] = clampUnitOutput(tmpR[i]);
        }
        return;
      }
      case InstrumentKind.PhysicalGranular: {
        const ksOut = new Float64Array(frames);
        const modalOut = this.#modalOut.subarray(0, frames);
        const gL = new Float64Array(frames);
        const gR = new Float64Array(frames);
        this.#karplus!.processBlock(null, ksOut);
        this.#modal!.processBlock(ksOut, modalOut);
        this.#granular!.renderBlock(gL, gR);
        for (let i = 0; i < frames; i += 1) {
          const m = modalOut[i] * 0.65;
          left[offset + i] = clampUnitOutput(m + gL[i] * 0.35);
          right[offset + i] = clampUnitOutput(m + gR[i] * 0.35);
        }
        return;
      }
      case InstrumentKind.Tanpura:
        this.#tanpura!.renderBlock(mono);
        break;
      case InstrumentKind.Sitar:
        this.#sitar!.renderBlock(mono);
        break;
      case InstrumentKind.Sarod:
        this.#sarod!.renderBlock(mono);
        break;
      case InstrumentKind.Veena:
        this.#veena!.renderBlock(mono);
        break;
      case InstrumentKind.Santoor:
        this.#santoor!.renderBlock(mono);
        break;
      case InstrumentKind.Bansuri:
        this.#bansuri!.renderBlock(mono);
        break;
      case InstrumentKind.Shehnai:
        this.#shehnai!.renderBlock(mono);
        break;
      case InstrumentKind.Harmonium:
        this.#harmonium!.renderBlock(mono);
        break;
      case InstrumentKind.Sarangi:
        this.#sarangi!.renderBlock(mono);
        break;
      default:
        this.#percussion!.renderBlock(mono);
        break;
    }

    void subL;
    void subR;
    for (let i = 0; i < frames; i += 1) {
      const s = flushDenormal(clampUnitOutput(mono[i]));
      left[offset + i] = s;
      right[offset + i] = s;
    }
  }
}

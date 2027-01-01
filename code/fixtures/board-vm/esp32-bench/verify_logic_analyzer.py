#!/usr/bin/env python3
"""Check a digital analyzer channel against one sealed benchmark trace.

A transition is timed somewhere inside its GPIO-write hook. Comparison
uses those hook windows and one affine clock alignment. The within-capture
interval check also reports pulse widths between successive transitions.
"""

import argparse
import csv
from decimal import Decimal, InvalidOperation
import hashlib
from itertools import pairwise
import json
from pathlib import Path
import re

from analyze import cyc, parse_collect

SECOND = Decimal(1)
UNITS = {
    's': SECOND,
    'ms': Decimal('0.001'),
    'us': Decimal('0.000001'),
    'ns': Decimal('0.000000001'),
    'ps': Decimal('0.000000000001'),
    'fs': Decimal('0.000000000000001'),
}


def number(value):
    try:
        result = Decimal(value)
    except InvalidOperation as error:
        raise ValueError(f'invalid timestamp or tolerance {value!r}') from error
    if not result.is_finite():
        raise ValueError('timestamps and tolerances must be finite')
    return result


def channel_index(names, channel):
    if channel is None and len(names) == 1:
        return 0
    matches = [index for index, name in enumerate(names) if name == channel]
    if len(matches) != 1:
        raise ValueError(f'choose an unambiguous --channel from {", ".join(names)}')
    return matches[0]


def csv_samples(path, channel):
    with path.open(encoding='utf-8-sig', newline='') as stream:
        rows = csv.reader(stream)
        header = [field.strip() for field in next(rows, [])]
        if len(header) < 2:
            raise ValueError('expected a CSV header with time and digital channels')
        time_column = re.fullmatch(r'time\s*[\[(](s|ms|us|ns)[\])]', header[0], re.I)
        if time_column is None:
            raise ValueError('export timestamps and separate digital columns')
        units = UNITS[time_column[1].lower()]
        selected = 1 + channel_index(header[1:], channel)
        for row in rows:
            if not row:
                continue
            if len(row) != len(header):
                raise ValueError('CSV row has the wrong number of columns')
            yield number(row[0].strip()) * units, row[selected].strip()


def vcd_tokens(path):
    with path.open(encoding='utf-8') as stream:
        for line in stream:
            yield from line.split()


def directive(tokens):
    values = []
    for token in tokens:
        if token == '$end':
            return values
        values.append(token)
    raise ValueError('unterminated VCD directive')


def vcd_samples(path, channel):
    tokens = iter(vcd_tokens(path))
    scope = []
    signals = []
    units = None
    for token in tokens:
        if not token.startswith('$'):
            raise ValueError('invalid VCD header')
        values = directive(tokens)
        if token == '$scope':
            if len(values) != 2:
                raise ValueError('invalid VCD scope')
            scope.append(values[1])
        elif token == '$upscope':
            if not scope:
                raise ValueError('unbalanced VCD scopes')
            scope.pop()
        elif token == '$timescale':
            match = re.fullmatch(r'(1|10|100)(s|ms|us|ns|ps|fs)', ''.join(values))
            if not match:
                raise ValueError('unsupported VCD timescale')
            units = int(match[1]) * UNITS[match[2]]
        elif token == '$var':
            if len(values) < 4:
                raise ValueError('invalid VCD variable')
            if values[1] == '1':
                signals.append(('.'.join([*scope, values[3]]), values[2]))
        elif token == '$enddefinitions':
            break
    else:
        raise ValueError('missing VCD enddefinitions')
    if units is None:
        raise ValueError('missing VCD timescale')
    names = [name for name, _ in signals]
    # Accept a short channel name when its leaf is unique.
    if channel is not None and channel not in names:
        index = channel_index([name.rsplit('.', 1)[-1] for name in names], channel)
    else:
        index = channel_index(names, channel)
    _, selected = signals[index]
    timestamp = Decimal(0)
    for token in tokens:
        if token.startswith('#'):
            tick = token[1:]
            if not tick.isascii() or not tick.isdecimal():
                raise ValueError('invalid VCD timestamp')
            next_time = Decimal(tick) * units
            if next_time < timestamp:
                raise ValueError('VCD timestamps went backwards')
            timestamp = next_time
        elif token in {'$dumpvars', '$dumpall', '$dumpon', '$dumpoff', '$end'}:
            continue
        elif token.startswith('$'):
            directive(tokens)
        elif token[0] in '01xXzZ' and token[1:] == selected:
            yield timestamp, token[0]
        elif token[0] in 'bBrR':
            code = next(tokens, None)
            if code == selected:
                yield timestamp, token[1:]


def capture_edges(samples, start=None, stop=None):
    level = None
    previous_time = None
    initial = None
    result = []
    for timestamp, raw in samples:
        if previous_time is not None and timestamp < previous_time:
            raise ValueError('capture timestamps went backwards')
        previous_time = timestamp
        if stop is not None and timestamp > stop:
            break
        if not raw:  # A sparse CSV row for some other channel.
            continue
        if raw not in ('0', '1'):
            raise ValueError('selected channel contains a non-binary value')
        value = int(raw)
        if start is not None and timestamp < start:
            level = value
            continue
        if initial is None:
            initial = level if level is not None else value
        if level is not None and value != level:
            if result and timestamp <= result[-1][0]:
                raise ValueError('multiple selected-channel edges have one timestamp')
            result.append((timestamp, value))
        level = value
    if initial is None or not result:
        raise ValueError('capture contains no selected-channel transitions')
    return initial, result


def sealed_trial(trace, trial_index):
    boot, _, trials, boots = parse_collect(trace)
    if boot is None or len(boots) != 1 or not 0 <= trial_index < len(trials):
        raise ValueError('expected one sealed boot and an existing trial index')
    trial = trials[trial_index]
    header = trial['hdr']
    events = trial['events']
    if (not trial['intact'] or header.get('status') != '0' or not events
            or header.get('overflow') != '0' or header.get('n') != str(len(events))):
        raise ValueError('selected trial was incomplete or failed')
    if any(event[0] == 7 for event in events):
        raise ValueError('selected trial recorded a refused effect')
    if 'cpu_hz' in boot:
        hz = int(boot['cpu_hz'])
    elif 'cpu_mhz' in boot:
        hz = int(boot['cpu_mhz']) * 1_000_000
    else:
        raise ValueError('sealed boot did not report the device counter frequency')
    if hz <= 0:
        raise ValueError('expected a positive device counter frequency')
    return hz, trial


def device_windows(trace, trial_index, pin, initial):
    hz, trial = sealed_trial(trace, trial_index)
    header, events = trial['hdr'], trial['events']
    start = events[0][3]
    call = int(header.get('call', '0'))
    windows = []
    level = initial
    previous_end = 0
    for kind, event_pin, value, t_in, t_out in events:
        low = cyc(start, t_in)
        high = cyc(start, t_out)
        if not previous_end <= low <= high <= call:
            raise ValueError('device counter windows do not fit the trial')
        previous_end = high
        if kind != 2 or event_pin != pin:
            continue
        if value not in (0, 1):
            raise ValueError('device recorded a non-binary GPIO write')
        if value != level:
            windows.append((Decimal(low) / hz, Decimal(high) / hz, value))
            level = value
    return hz, windows


def i2c_frames(data, clock):
    """Decode STOP-delimited 7-bit transfers from a high/high idle sample."""
    sda, data_edges = data
    scl, clock_edges = clock
    if (sda, scl) != (1, 1):
        raise ValueError('I2C window must start with both lines high')
    edges = sorted([(t, 0, v) for t, v in data_edges] + [(t, 1, v) for t, v in clock_edges])
    if any(a[0] == b[0] for a, b in pairwise(edges)):
        raise ValueError('capture resolution does not separate SDA and SCL changes')
    frames = []
    start = None
    bits = []
    for timestamp, line, level in edges:
        if line == 1:
            scl = level
            if scl and start is not None:
                bits.append((timestamp, sda))
            continue
        sda = level
        if not scl:
            continue
        if not sda:
            if start is not None:
                raise ValueError('expected STOP before the next I2C START')
            start, bits = timestamp, []
        elif start is not None:
            if len(bits) % 9 == 1 and bits[-1][1] == 0:
                # STOP may require one final SCL rise with SDA still low.
                bits.pop()
            if not bits or len(bits) % 9:
                raise ValueError('incomplete I2C byte or ACK')
            words = []
            for i in range(0, len(bits), 9):
                byte = sum(bits[i + bit][1] << (7 - bit) for bit in range(8))
                words.append([byte, bits[i + 8][1]])
            frames.append((start, timestamp, words))
            start = None
    if start is not None or (sda, scl) != (1, 1) or not frames:
        raise ValueError('I2C window must end after a full STOP with both lines high')
    return frames


def i2c_alignment(trace, trial_index, data, clock, tolerance, ppm):
    from check_sensor import check_trial

    hz, trial = sealed_trial(trace, trial_index)
    check_trial(trial)
    origin = trial['events'][0][3]
    transfers = []
    for kind, address, arg, low, high in trial['events']:
        if kind not in (9, 10):
            continue
        wire_address = (address & 127) << 1
        if kind == 10:
            words = [[wire_address | 1, 0], [arg, 1]]
        else:
            payload = [arg >> 8, arg & 255] if address & 128 else [arg]
            words = [[wire_address, 0]] + [[byte, 0] for byte in payload]
        transfers.append((words, Decimal(cyc(origin, low)) / hz, Decimal(cyc(origin, high)) / hz))

    frames = i2c_frames(data, clock)
    if [words for _, _, words in frames] != [words for words, _, _ in transfers]:
        raise ValueError('I2C addresses, payload bytes or ACK/NACK bits disagree with the device trace')
    edges = [(t, role) for start, stop, _ in frames for t, role in ((start, 0), (stop, 1))]
    windows = [(lo, hi, role) for _, lo, hi in transfers for role in (0, 1)]
    return hz, dict(compare(edges, windows, tolerance, ppm),
                    bus='i2c', transactions=len(frames),
                    framing=[words for _, _, words in frames])


def compare(edges, windows, tolerance, ppm):
    if [value for _, value in edges] != [value for _, _, value in windows]:
        raise ValueError(f'capture edge sequence differs from device writes '
                         f'({len(edges)} observed, {len(windows)} expected)')
    if not windows:
        raise ValueError('no transition-producing writes on the selected pin')
    rate_allowance = ppm / 1_000_000
    allowed_low = SECOND - rate_allowance
    allowed_high = SECOND + rate_allowance
    rate_low, rate_high = allowed_low, allowed_high

    # An edge allows an offset interval for any fixed clock rate. Two
    # such intervals overlap exactly when these lower/upper rate
    # constraints hold. Pairwise overlap of intervals implies a common
    # offset for the entire capture, including pairs far apart in time.
    slack = 2 * tolerance
    for index, ((time, _), (low, high, _)) in enumerate(zip(edges, windows, strict=True)):
        for before in range(index):
            start, end, _ = windows[before]
            difference = time - edges[before][0]
            min_gap, max_gap = low - end, high - start
            if max_gap > 0:
                rate_low = max(rate_low, (difference - slack) / max_gap)
            elif difference > slack:
                rate_low = Decimal("Infinity")
            if min_gap > 0:
                rate_high = min(rate_high, (difference + slack) / min_gap)

    intervals = []
    for index, ((before, level), (after, next_level)) in enumerate(pairwise(edges)):
        width = after - before
        minimum = (windows[index + 1][0] - windows[index][1]) * allowed_low
        maximum = (windows[index + 1][1] - windows[index][0]) * allowed_high
        intervals.append({
            'level': level,
            'next_level': next_level,
            'observed_s': str(width),
            'device_min_s': str(minimum),
            'device_max_s': str(maximum),
            'tolerance_s': str(slack),
            'match': minimum - slack <= width <= maximum + slack,
        })
    offset_range, rate_range = None, None
    if rate_low <= rate_high:
        rate = (rate_low + rate_high) / 2
        lower = max(time - high * rate - tolerance
                    for (time, _), (_, high, _) in zip(edges, windows, strict=True))
        upper = min(time - low * rate + tolerance
                    for (time, _), (low, _, _) in zip(edges, windows, strict=True))
        if lower <= upper:
            offset_range = [str(lower), str(upper)]
            rate_range = [str(rate_low), str(rate_high)]
    return {
        'edges': len(edges),
        'clock_rate_range': rate_range,
        'offset_range_s_at_midpoint_rate': offset_range,
        'intervals': intervals,
        'match': offset_range is not None and all(row['match'] for row in intervals),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('capture',type=Path,help='raw digital CSV or scalar VCD')
    parser.add_argument('trace',type=Path,help='the bench host collect output')
    parser.add_argument('--pin',type=int,default=2)
    parser.add_argument('--trial',type=int,default=0,help='zero-based trace index')
    parser.add_argument('--channel',help='CSV column or VCD signal name')
    parser.add_argument('--sda',help='I2C data column or VCD signal')
    parser.add_argument('--scl',help='I2C clock column or VCD signal')
    parser.add_argument('--start',type=number,help='capture window start in seconds')
    parser.add_argument('--stop',type=number,help='capture window end in seconds')
    parser.add_argument('--tolerance-us',type=number,default=Decimal(0))
    parser.add_argument('--clock-ppm',type=number,default=Decimal(0))
    args = parser.parse_args()
    if args.tolerance_us < 0 or not 0 <= args.clock_ppm < 1_000_000 or not 0 <= args.pin <= 65535:
        parser.error('pin and timing allowances must be in range')
    if args.start is not None and args.stop is not None and args.start>=args.stop:
        parser.error('capture start must precede stop')
    if bool(args.sda) != bool(args.scl) or (args.sda and (args.channel or args.sda == args.scl)):
        parser.error('select distinct --sda and --scl channels together, or one GPIO --channel')
    try:
        reader = {'.csv':csv_samples,'.vcd':vcd_samples}.get(args.capture.suffix.lower())
        if reader is None:
            raise ValueError('capture must be a CSV or VCD file')
        def capture(channel):
            return capture_edges(reader(args.capture, channel), args.start, args.stop)
        tolerance = args.tolerance_us * UNITS['us']
        if args.sda:
            hz,result = i2c_alignment(args.trace,args.trial,capture(args.sda),capture(args.scl),
                                      tolerance,args.clock_ppm)
        else:
            initial,edges = capture(args.channel)
            hz,windows = device_windows(args.trace,args.trial,args.pin,initial)
            result = compare(edges,windows,tolerance,args.clock_ppm)
        boot, _, trials, _ = parse_collect(args.trace)
        with args.capture.open('rb') as capture, args.trace.open('rb') as trace:
            receipt = {
                'board': boot.get('board'),
                'workload': trials[args.trial]['hdr'].get('wl'),
                'capture_sha256': hashlib.file_digest(capture, 'sha256').hexdigest(),
                'trace_sha256': hashlib.file_digest(trace, 'sha256').hexdigest(),
            }
    except (OSError,ValueError,KeyError,IndexError) as error:
        parser.exit(2,f'verification failed: {error}\n')
    print(json.dumps({'pin':args.pin,'trial':args.trial,'cpu_hz':hz,**receipt,**result},indent=2))
    return 0 if result['match'] else 1


if __name__=='__main__':
    raise SystemExit(main())

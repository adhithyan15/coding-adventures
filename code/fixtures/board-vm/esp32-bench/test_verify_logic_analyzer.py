"""GPIO export alignment, wrapped device counters and negative controls."""

from decimal import Decimal as D
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from analyze import fnv1a
from verify_logic_analyzer import capture_edges, compare, csv_samples, device_windows, i2c_frames, vcd_samples


def seal(*lines):
    body = ''.join(line + '\n' for line in lines)
    return body + f'#SUM {fnv1a(body.encode())}\n'


def device_trace():
    start = 2**32 - 50
    rows = [(1,2,1,0,10), (2,2,1,20,24), (2,2,1,26,28),
            (5,0,1,30,1030), (2,2,0,1040,1044), (4,2,0,1050,1060)]
    events = [f'{kind} {pin} {value} {(start+low)%2**32} {(start+high)%2**32}'
              for kind,pin,value,low,high in rows]
    return (
        seal('#BVMBOOT board=pico mode=embedded cpu_hz=1000000') +
        seal('#BVMTRACE status=0 overflow=0 call=1200 n=6', *events)
    )


class LogicAnalyzerTests(unittest.TestCase):
    def test_i2c_framing_accepts_address_payload_and_ack(self):
        # 7-bit address 0x76 with write direction, then register 0xd0.
        bits = [int(v) for byte in (0xec, 0xd0) for v in f'{byte:08b}0']
        sda, scl = [(D(1), 0)], [(D(2), 0)]
        level = 0
        for i, bit in enumerate(bits):
            t = D(4 * i + 3)
            if bit != level:
                sda.append((t, bit))
                level = bit
            scl.extend([(t + 1, 1), (t + 2, 0)])
        stop = D(4 * len(bits) + 4)
        scl.append((stop - 1, 1))
        sda.append((stop, 1))
        self.assertEqual(i2c_frames((1, sda), (1, scl)), [(D(1), stop, [[0xec, 0], [0xd0, 0]])])
        with self.assertRaisesRegex(ValueError, 'full STOP'):
            i2c_frames((1, sda[:-1]), (1, scl))

    def test_csv_cli_accepts_repeated_samples_and_device_wrap(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            trace = root/'device.txt'
            trace.write_text(device_trace())
            csv = root/'digital.csv'
            csv.write_text('Time [s],Channel 0,Channel 1\n'
                           '5,0,0\n5.000022,1,0\n5.000026,1,1\n'
                           '5.001042,0,1\n5.001050,0,1\n')
            script = Path(__file__).with_name('verify_logic_analyzer.py')
            result = subprocess.run([sys.executable,'-B',str(script),str(csv),str(trace),
                                     '--channel','Channel 0'], capture_output=True,text=True)
            self.assertEqual(result.returncode,0,result.stderr)
            report = json.loads(result.stdout)
            self.assertEqual(report['edges'],2)
            self.assertEqual(report['intervals'][0]['observed_s'],'0.001020')

    def test_vcd_scoped_multiline_timescale_and_clip(self):
        with tempfile.TemporaryDirectory() as folder:
            vcd = Path(folder)/'digital.vcd'
            vcd.write_text('$timescale\n 10 ns\n$end\n$scope module bench $end\n'
                           '$var wire 1 ! pin $end\n$scope module other $end\n'
                           '$var wire 1 @ pin $end\n$upscope $end\n$upscope $end\n'
                           '$enddefinitions $end\n$dumpvars\n0!\n0@\n$end\n'
                           '#100\n1@\n#200\n1!\n#400\n0!\n#500\n1!\n')
            initial,edges=capture_edges(vcd_samples(vcd,'bench.pin'),D('0.000001'),D('0.000004'))
            self.assertEqual(initial,0)
            self.assertEqual(edges,[(D('0.000002'),1),(D('0.000004'),0)])
            with self.assertRaisesRegex(ValueError,'unambiguous'):
                list(vcd_samples(vcd,'pin'))

    def test_wrong_pulse_width_and_extra_edge_fail(self):
        windows=[(D(0),D(1),1),(D(3),D(4),0)]
        report=compare([(D(5),1),(D(11),0)],windows,D(0),D(0))
        self.assertFalse(report['match'])
        self.assertFalse(report['intervals'][0]['match'])
        with self.assertRaisesRegex(ValueError,'sequence differs'):
            compare([(D(5),1),(D(8),0),(D(9),1)],windows,D(0),D(0))

    def test_individually_plausible_widths_still_need_one_alignment(self):
        windows=[(D(0),D(1),1),(D(2),D(3),0),(D(4),D(5),1)]
        report=compare([(D(1),1),(D('3.9'),0),(D('6.5'),1)],windows,D(0),D(0))
        self.assertTrue(all(row['match'] for row in report['intervals']))
        self.assertFalse(report['match'])

    def test_unknown_channel_and_unsealed_trace_are_rejected(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            csv=root/'digital.csv'
            csv.write_text('Time [s],D0,D1\n0,0,0\n1,1,0\n')
            with self.assertRaisesRegex(ValueError,'unambiguous'):
                list(csv_samples(csv,None))
            trace=root/'device.txt'
            trace.write_text(device_trace().rsplit('#SUM ',1)[0])
            with self.assertRaisesRegex(ValueError,'incomplete'):
                device_windows(trace,0,2,0)


if __name__=='__main__':
    unittest.main()

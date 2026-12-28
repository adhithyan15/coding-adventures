"""Explicit composition of the audited repair adapter and CPU coverage trainer."""
import argparse
from pathlib import Path

from source_curriculum.train import train
from . import app


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('base', 'targets', 'base_run', 'parent', 'output'):
        parser.add_argument(name, type=Path)
    parser.add_argument('--batch-size', type=int, default=32)
    parser.add_argument('--tail-count', type=int, default=100000)
    parser.add_argument('--seed', type=int, default=104729)
    parser.add_argument('--checkpoint-every', type=int, default=5000)
    parser.add_argument('--allow-assistant-synthetic', action='store_true')
    parser.add_argument('--resume', type=Path)
    parser.add_argument('--stop-after', type=int)
    return train(**vars(parser.parse_args(argv)), dataset_adapter=app)


if __name__ == '__main__':
    main()

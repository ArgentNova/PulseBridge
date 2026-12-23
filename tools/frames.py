"""Summarize a same-camera recording. One row per eligible iPhone alert."""
import argparse
import csv
import math
from decimal import Decimal


def analyze(rows, fps):
    if not fps.is_finite() or fps <= 0:
        raise ValueError('fps must be positive')
    ids, delays = set(), []
    for row in rows:
        key = row['seq'].strip()
        if not key or key in ids:
            raise ValueError('empty or duplicate sequence number')
        ids.add(key)
        phone = int(row['iphone_frame'])
        if row['windows_frame'].strip():
            delays.append(Decimal(int(row['windows_frame']) - phone) * 1000 / fps)
    if not ids:
        raise ValueError('no eligible alerts')
    delays.sort()
    result = {'eligible':len(ids), 'missing':len(ids)-len(delays),
              'under_200_pct':100*sum(t < 200 for t in delays)/len(ids)}
    for p in (50, 95, 99):
        result[f'p{p}_ms'] = delays[math.ceil(len(delays)*p/100)-1] if delays else None
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('csv')
    parser.add_argument('--fps', type=Decimal, required=True)
    args = parser.parse_args()
    with open(args.csv, encoding='utf-8-sig', newline='') as f:
        for name, value in analyze(csv.DictReader(f), args.fps).items():
            print(name, f'{value:.3f}' if isinstance(value, (Decimal, float)) else value)

"""Choose the committed mainnet subset from a sample fetched by
mainnet_sample.py, so that every feature the review or the grammar
distinguishes occurs: each body field, each certificate kind, sets with
and without tag 258, outputs in array and map form, datum hashes, inline
datums, reference scripts, Byron and pointer addresses, indefinite-length
arrays, validity slots whose time overflows 64 bits.

Usage: python3 mainnet_subset.py <sample-dir> <out-dir> [per-feature]

For each feature, the smallest transactions having it are taken, up to
<per-feature> (default 6); the choice depends only on the sample.
"""

import os
import shutil
import sys

# Importing the survey's reader must leave no __pycache__ beside it.
sys.dont_write_bytecode = True
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "../../../hardware/stm32-measurements/decoder-footprint/survey"))
from nesting_survey import Arr, Map, Tag, decode  # noqa: E402


def get(m, k):
    if isinstance(m, Map):
        for key, v in m:
            if key == k:
                return v
    return None


def items(x):
    if isinstance(x, Tag) and x.tag == 258:
        x = x.value
    return list(x) if isinstance(x, Arr) else []


def features(cbor):
    tx = decode(cbor)
    body = tx[0]
    out = set()
    for k, _ in body:
        out.add(f"body key {k}")
    for k in (0, 13, 14, 18, 4, 20):
        v = get(body, k)
        if v is not None:
            out.add(f"body key {k} {'tagged' if isinstance(v, Tag) else 'plain'}")
    for c in items(get(body, 4)):
        out.add(f"certificate {c[0]}")
    for p in items(get(body, 20)):
        out.add(f"proposal {p[2][0] if isinstance(p[2], Arr) else p[2]}")
    for o in items(get(body, 1)):
        if isinstance(o, Map):
            out.add("output map")
            a = get(o, 0)
            d = get(o, 2)
            if d is not None:
                out.add(f"datum option {d[0]}")
            if get(o, 3) is not None:
                out.add("reference script")
        else:
            out.add("output array")
            a = o[0]
            if len(o) > 2:
                out.add("legacy datum hash")
        if isinstance(a, bytes) and a:
            out.add(f"address type {a[0] >> 4}")
    for k in (3, 8):
        v = get(body, k)
        if isinstance(v, int) and v + 1_591_566_291 >= 2**64:
            out.add(f"slot overflow {k}")
    if b"\x9f" in cbor:
        out.add("indefinite array somewhere")
    return out


def main():
    sample, out, per = sys.argv[1], sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 6
    rows = []
    for line in open(os.path.join(sample, "manifest.tsv")):
        tx, height, size, sha = line.split("\t")
        rows.append((int(size), tx))
    rows.sort()
    chosen, count = [], {}
    for size, tx in rows:
        with open(os.path.join(sample, "tx", tx + ".cbor"), "rb") as f:
            cbor = f.read()
        fs = features(cbor)
        if any(count.get(f, 0) < per for f in fs):
            chosen.append(tx)
            for f in fs:
                count[f] = count.get(f, 0) + 1
    os.makedirs(out, exist_ok=True)
    for tx in chosen:
        shutil.copy(os.path.join(sample, "tx", tx + ".cbor"), os.path.join(out, tx + ".cbor"))
    for f in sorted(count):
        print(f"{count[f]:6} {f}")
    print(f"{len(chosen)} transactions", file=sys.stderr)


if __name__ == "__main__":
    main()

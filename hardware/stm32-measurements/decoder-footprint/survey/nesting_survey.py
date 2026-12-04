"""Nesting depth of Plutus data, metadata and native scripts in mainnet
transactions, read from Koios (https://api.koios.rest, public, read-only).

Usage: python3 nesting_survey.py <out-dir> <seed> <random-alonzo> <random-shelley> <recent-run>

Sampling (seeded: the same seed and tip give the same blocks):
  - <random-alonzo> block heights uniform over [ALONZO_FIRST, tip]
  - <random-shelley> block heights uniform over [SHELLEY_FIRST, ALONZO_FIRST)
  - <recent-run> consecutive blocks ending at the tip
Every transaction of every sampled block is fetched as CBOR (/tx_cbor) and
measured.

Depth: a leaf (integer, byte or text string, simple value) is 0; an array
or a map is 1 + the deepest of its elements (keys and values); a tag is
1 + the depth of its content. Plutus data, metadatum, native script: the
depth of that item itself (an inline datum is the item inside the
tag-24 byte string, not counting the tag). "whole" is the depth of the
whole transaction, descending into every tag-24 byte string that holds
well-formed CBOR (the tag counts one level).
"""

import json
import os
import random
import sys
import time
import urllib.request

sys.setrecursionlimit(200_000)

KOIOS = "https://api.koios.rest/api/v1"
SHELLEY_FIRST = 4_490_511
ALONZO_FIRST = 6_236_060


def post(path, body):
    for attempt in range(6):
        try:
            req = urllib.request.Request(
                KOIOS + path,
                data=json.dumps(body).encode(),
                headers={"content-type": "application/json", "accept": "application/json"},
            )
            with urllib.request.urlopen(req, timeout=120) as r:
                return json.load(r)
        except Exception as e:  # noqa: BLE001 - retried, then raised
            print(f"retry {path} {attempt}: {e}", file=sys.stderr)
            time.sleep(2 + 3 * attempt)
    raise RuntimeError(path)


def get(path):
    for attempt in range(6):
        try:
            with urllib.request.urlopen(KOIOS + path, timeout=120) as r:
                return json.load(r)
        except Exception as e:  # noqa: BLE001
            print(f"retry {path} {attempt}: {e}", file=sys.stderr)
            time.sleep(2 + 3 * attempt)
    raise RuntimeError(path)


# --- a minimal CBOR reader keeping tags -----------------------------------

class Tag:
    def __init__(self, tag, value):
        self.tag, self.value = tag, value


class Arr(list):
    pass


class Map(list):  # list of (key, value)
    pass


def read(b, i):
    ib = b[i]
    major, info = ib >> 5, ib & 31
    i += 1

    def arg(info, i):
        if info < 24:
            return info, i
        n = {24: 1, 25: 2, 26: 4, 27: 8}[info]
        return int.from_bytes(b[i:i + n], "big"), i + n

    if major in (0, 1):
        v, i = arg(info, i)
        return (v if major == 0 else -1 - v), i
    if major in (2, 3):
        if info == 31:
            out = b""
            while b[i] != 0xFF:
                chunk, i = read(b, i)
                out += chunk if isinstance(chunk, bytes) else chunk.encode()
            return (out if major == 2 else out.decode()), i + 1
        n, i = arg(info, i)
        raw = b[i:i + n]
        return (raw if major == 2 else raw.decode("utf-8", "replace")), i + n
    if major == 4:
        out = Arr()
        if info == 31:
            while b[i] != 0xFF:
                x, i = read(b, i)
                out.append(x)
            return out, i + 1
        n, i = arg(info, i)
        for _ in range(n):
            x, i = read(b, i)
            out.append(x)
        return out, i
    if major == 5:
        out = Map()
        if info == 31:
            while b[i] != 0xFF:
                k, i = read(b, i)
                v, i = read(b, i)
                out.append((k, v))
            return out, i + 1
        n, i = arg(info, i)
        for _ in range(n):
            k, i = read(b, i)
            v, i = read(b, i)
            out.append((k, v))
        return out, i
    if major == 6:
        t, i = arg(info, i)
        v, i = read(b, i)
        return Tag(t, v), i
    # major 7
    if info < 24:
        return ("simple", info), i
    n = {24: 1, 25: 2, 26: 4, 27: 8}[info]
    return ("simple", b[i:i + n]), i + n


def decode(b):
    v, i = read(b, 0)
    if i != len(b):
        raise ValueError("trailing bytes")
    return v


def depth(x, embedded=False):
    if isinstance(x, Arr):
        return 1 + max((depth(e, embedded) for e in x), default=0)
    if isinstance(x, Map):
        return 1 + max((max(depth(k, embedded), depth(v, embedded)) for k, v in x), default=0)
    if isinstance(x, Tag):
        if embedded and x.tag == 24 and isinstance(x.value, bytes):
            try:
                return 1 + depth(decode(x.value), embedded)
            except Exception:  # noqa: BLE001 - not CBOR: a leaf
                return 1
        return 1 + depth(x.value, embedded)
    return 0


def get_key(m, k):
    if isinstance(m, Map):
        for kk, v in m:
            if kk == k:
                return v
    return None


def items(x):
    """Elements of an array or of a tag-258 set."""
    if isinstance(x, Tag) and x.tag == 258:
        x = x.value
    return list(x) if isinstance(x, Arr) else []


def measure(cbor):
    tx = decode(cbor)
    body, wit = tx[0], tx[1]
    aux = tx[3] if len(tx) == 4 else (tx[2] if len(tx) == 3 else None)
    r = {"size": len(cbor), "whole": depth(tx, embedded=True),
         "inline_datum": [], "witness_datum": [], "redeemer": [],
         "metadata": [], "native_script": []}
    for o in items(get_key(body, 1)):
        d = get_key(o, 2)
        if isinstance(d, Arr) and len(d) == 2 and d[0] == 1 and isinstance(d[1], Tag):
            r["inline_datum"].append(depth(decode(d[1].value)))
    if isinstance(wit, Map):
        for d in items(get_key(wit, 4)):
            r["witness_datum"].append(depth(d))
        reds = get_key(wit, 5)
        if isinstance(reds, Map):
            for _, v in reds:
                r["redeemer"].append(depth(v[0]))
        else:
            for e in items(reds):
                r["redeemer"].append(depth(e[2]))
        for s in items(get_key(wit, 1)):
            r["native_script"].append(depth(s))
    md = None
    if isinstance(aux, Map):
        md = aux
    elif isinstance(aux, Arr) and aux:
        md = aux[0]
        for s in items(aux[1]) if len(aux) > 1 else []:
            r["native_script"].append(depth(s))
    elif isinstance(aux, Tag) and aux.tag == 259:
        md = get_key(aux.value, 0)
        for s in items(get_key(aux.value, 1)):
            r["native_script"].append(depth(s))
    if isinstance(md, Map):
        for _, v in md:
            r["metadata"].append(depth(v))
    return r


def main():
    out, seed, n_alonzo, n_shelley, n_recent = sys.argv[1], *map(int, sys.argv[2:6])
    os.makedirs(out, exist_ok=True)
    tip = get("/tip")[0]["block_height"]
    rng = random.Random(seed)
    heights = sorted(set(
        rng.sample(range(ALONZO_FIRST, tip + 1), n_alonzo)
        + rng.sample(range(SHELLEY_FIRST, ALONZO_FIRST), n_shelley)
        + list(range(tip - n_recent + 1, tip + 1))))
    blocks = []
    for k in range(0, len(heights), 50):
        chunk = heights[k:k + 50]
        blocks += get("/blocks?select=hash,block_height,tx_count&block_height=in.("
                      + ",".join(map(str, chunk)) + ")")
    tx_hashes = []
    with_txs = [b["hash"] for b in blocks if b["tx_count"]]
    for k in range(0, len(with_txs), 20):
        for t in post("/block_txs", {"_block_hashes": with_txs[k:k + 20]}):
            tx_hashes.append((t["block_height"], t["tx_hash"]))
    print(f"tip {tip}; {len(blocks)} blocks; {len(tx_hashes)} transactions", file=sys.stderr)
    results = []
    by_hash = dict((h, bh) for bh, h in tx_hashes)
    hashes = [h for _, h in tx_hashes]
    for k in range(0, len(hashes), 50):
        for t in post("/tx_cbor", {"_tx_hashes": hashes[k:k + 50]}):
            cbor = bytes.fromhex(t["cbor"])
            try:
                r = measure(cbor)
            except Exception as e:  # noqa: BLE001 - recorded, never dropped
                r = {"error": repr(e), "size": len(cbor)}
            r["tx"] = t["tx_hash"]
            r["block_height"] = by_hash[t["tx_hash"]]
            results.append(r)
        print(f"{len(results)}/{len(hashes)}", file=sys.stderr)
    with open(os.path.join(out, "results.jsonl"), "w") as f:
        for r in results:
            f.write(json.dumps(r) + "\n")
    with open(os.path.join(out, "sample.json"), "w") as f:
        json.dump({"tip": tip, "seed": seed, "heights": heights,
                   "blocks": len(blocks), "transactions": len(hashes),
                   "measured": len(results)}, f)


if __name__ == "__main__":
    main()

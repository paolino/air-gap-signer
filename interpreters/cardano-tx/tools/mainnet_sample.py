"""Fetch a random sample of Conway-era mainnet transactions from Koios
(https://api.koios.rest, public, read-only), keeping their raw CBOR.

Usage: python3 mainnet_sample.py <out-dir> <seed> <random-blocks> <recent-blocks> [tip]

Sampling (seeded: the same seed and tip give the same blocks):
  - <random-blocks> block heights uniform over [first Conway block, tip]
  - <recent-blocks> consecutive blocks ending at the tip
Every transaction of every sampled block is fetched (/tx_cbor) and written
to <out-dir>/tx/<transaction id>.cbor; <out-dir>/manifest.tsv lists
transaction id, block height, size and SHA-256 of each, and
<out-dir>/sample.json the seed, tip and counts.
"""

import hashlib
import json
import os
import random
import sys
import time
import urllib.request

KOIOS = "https://api.koios.rest/api/v1"
CONWAY_FIRST_EPOCH = 507


def call(path, body=None):
    for attempt in range(8):
        try:
            req = urllib.request.Request(
                KOIOS + path,
                data=None if body is None else json.dumps(body).encode(),
                headers={"content-type": "application/json", "accept": "application/json"},
            )
            with urllib.request.urlopen(req, timeout=120) as r:
                return json.load(r)
        except Exception as e:  # noqa: BLE001 - retried, then raised
            print(f"retry {path} {attempt}: {e}", file=sys.stderr)
            time.sleep(2 + 3 * attempt)
    raise RuntimeError(path)


def main():
    out, seed, n_random, n_recent = sys.argv[1], *map(int, sys.argv[2:5])
    os.makedirs(os.path.join(out, "tx"), exist_ok=True)
    # A given tip makes the sample the same on every run.
    tip = int(sys.argv[5]) if len(sys.argv) > 5 else call("/tip")[0]["block_height"]
    first = call(f"/blocks?select=block_height&epoch_no=eq.{CONWAY_FIRST_EPOCH}"
                 "&order=block_height.asc&limit=1")[0]["block_height"]
    rng = random.Random(seed)
    heights = sorted(set(rng.sample(range(first, tip + 1), n_random)
                         + list(range(tip - n_recent + 1, tip + 1))))
    blocks = []
    for k in range(0, len(heights), 50):
        chunk = heights[k:k + 50]
        blocks += call("/blocks?select=hash,block_height,tx_count&block_height=in.("
                       + ",".join(map(str, chunk)) + ")")
    with_txs = [b["hash"] for b in blocks if b["tx_count"]]
    tx_hashes = []
    for k in range(0, len(with_txs), 20):
        for t in call("/block_txs", {"_block_hashes": with_txs[k:k + 20]}):
            tx_hashes.append((t["block_height"], t["tx_hash"]))
    print(f"tip {tip}; first Conway block {first}; {len(blocks)} blocks; "
          f"{len(tx_hashes)} transactions", file=sys.stderr)
    height = dict((h, bh) for bh, h in tx_hashes)
    hashes = [h for _, h in tx_hashes]
    rows = []
    for k in range(0, len(hashes), 50):
        for t in call("/tx_cbor", {"_tx_hashes": hashes[k:k + 50]}):
            cbor = bytes.fromhex(t["cbor"])
            with open(os.path.join(out, "tx", t["tx_hash"] + ".cbor"), "wb") as f:
                f.write(cbor)
            rows.append((t["tx_hash"], height[t["tx_hash"]], len(cbor),
                         hashlib.sha256(cbor).hexdigest()))
        print(f"{len(rows)}/{len(hashes)}", file=sys.stderr)
    rows.sort()
    with open(os.path.join(out, "manifest.tsv"), "w") as f:
        for r in rows:
            f.write("\t".join(map(str, r)) + "\n")
    with open(os.path.join(out, "sample.json"), "w") as f:
        json.dump({"tip": tip, "first_conway_block": first, "seed": seed,
                   "random_blocks": n_random, "recent_blocks": n_recent,
                   "blocks": len(blocks), "transactions": len(hashes),
                   "fetched": len(rows)}, f)


if __name__ == "__main__":
    main()

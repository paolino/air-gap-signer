"""Summarize results.jsonl from nesting_survey.py: per category, how many
items, the distribution of depths, the deepest with its transaction."""

import json
import sys
from collections import Counter

CATS = ["whole", "inline_datum", "witness_datum", "redeemer", "metadata", "native_script"]

rows = [json.loads(l) for l in open(sys.argv[1])]
errors = [r for r in rows if "error" in r]
rows = [r for r in rows if "error" not in r]
print(f"transactions measured: {len(rows)}; not measured (error): {len(errors)}")
for c in CATS:
    vals = []
    for r in rows:
        v = r[c]
        for d in (v if isinstance(v, list) else [v]):
            vals.append((d, r["tx"], r["block_height"]))
    if not vals:
        print(f"{c}: none")
        continue
    txs = len({t for _, t, _ in vals})
    dist = Counter(d for d, _, _ in vals)
    vals.sort(reverse=True)
    q = sorted(d for d, _, _ in vals)
    p = lambda f: q[min(len(q) - 1, int(f * len(q)))]
    print(f"{c}: {len(vals)} items in {txs} transactions; median {p(0.5)}, "
          f"99th percentile {p(0.99)}, max {vals[0][0]}")
    print("  depth histogram:", dict(sorted(dist.items())))
    for d, t, h in vals[:3]:
        print(f"  deepest: {d} tx {t} block {h}")

"""Packs plain data files, PREFIX.f32 with records one after another, into the layout that
bot/src/columns.rs writes: PREFIX.f32.zst, a column at a time, compressed by zstd at level
9, about a tenth of the size. Each packed file is unpacked again and compared bit for bit
with the original; only then does its header say `layout columns` and the original go.

    uv run python pack.py ../data/v2/gen-1 ../data/v2/gen-2 ...

A run stopped partway can be run again: a file already packed is checked against its
original, if that is still there, before the original is removed.
"""

import os
import subprocess
import sys

import numpy as np

from data import header


def same(packed, cols):
    """Whether `packed` unpacks to exactly the columns `cols`."""
    back = subprocess.run(["zstd", "-dcq", packed], capture_output=True, check=True).stdout
    return np.array_equal(np.frombuffer(back, dtype="<u4"), cols.view("<u4").ravel())


def columns(plain, width, n):
    rows = np.memmap(plain, dtype="<f4", mode="r").reshape(-1, width)
    assert len(rows) == n, f"{plain}: not as long as its header says"
    return np.ascontiguousarray(rows.T)


def pack(prefix):
    head = header(prefix)
    plain, packed = prefix + ".f32", prefix + ".f32.zst"
    width, n = int(head["width"]), int(head["records"])
    if head.get("layout") == "columns":
        if not os.path.exists(plain):
            return "packed already"
        assert same(packed, columns(plain, width, n)), f"{packed} differs from {plain}"
        os.remove(plain)
        return "packed already; original removed"
    cols = columns(plain, width, n)
    part = packed + ".part"
    with subprocess.Popen(["zstd", "-9", "-T4", "-q", "-f", "-o", part],
                          stdin=subprocess.PIPE) as p:
        p.stdin.write(cols.data)
        p.stdin.close()
    assert p.returncode == 0, f"zstd failed on {plain}"
    assert same(part, cols), f"{part} differs from {plain}"
    os.replace(part, packed)
    # the header names the layout, after the width
    with open(prefix + ".txt") as f:
        lines = f.readlines()
    k = next(i for i, line in enumerate(lines) if line.startswith("width "))
    lines.insert(k + 1, "layout columns\n")
    with open(prefix + ".txt.part", "w") as f:
        f.writelines(lines)
    os.replace(prefix + ".txt.part", prefix + ".txt")
    before = os.path.getsize(plain)
    os.remove(plain)
    return f"{before / 1e9:.2f} GB to {os.path.getsize(packed) / 1e9:.2f} GB"


if __name__ == "__main__":
    for prefix in sys.argv[1:]:
        print(prefix, pack(prefix), flush=True)

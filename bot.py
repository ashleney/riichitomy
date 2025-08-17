import os
import sys
import subprocess

os.chmod("./riichitomy", 0o744)
proc = subprocess.Popen(
    ["./riichitomy", *sys.argv[1:]],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    stderr=sys.stderr,
    text=True,
)
assert proc.stdin is not None
assert proc.stdout is not None

while True:
    line = sys.stdin.readline()
    proc.stdin.write(line)
    proc.stdin.flush()

    out_line = proc.stdout.readline()
    sys.stdout.write(out_line)
    sys.stdout.flush()

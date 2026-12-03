#!/bin/sh
# Big-archive benchmark: 200,000 entries. Prints "BENCH <name> <ms>" lines.
# With --check, fails when a measurement exceeds its limit in scripts/bench-limits.txt.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --quiet
DIR=$(mktemp -d "${TMPDIR:-/tmp}/koffer-bench.XXXXXX")
trap 'rm -rf "$DIR"' EXIT
mkdir -p "$DIR/config" "$DIR/cache"
python3 - "$DIR" <<'PY'
import sys, tarfile, io, zipfile, time
d = sys.argv[1]
t = time.time()
with zipfile.ZipFile(f"{d}/flat.zip", "w", zipfile.ZIP_DEFLATED) as z:
    for i in range(200_000):
        z.writestr(f"f{i:06}.txt", f"file {i}\n" * 3)
with tarfile.open(f"{d}/tree.tar.gz", "w:gz") as tf:
    for dd in range(200):
        for f in range(1000):
            data = f"dir {dd} file {f}\n".encode()
            info = tarfile.TarInfo(f"tree/d{dd:03}/f{f:04}.txt"); info.size = len(data)
            tf.addfile(info, io.BytesIO(data))
print(f"generated fixtures in {time.time()-t:.1f} s", file=sys.stderr)
PY
LOG="$DIR/bench.log"
python3 - "$DIR" >>"$LOG" <<'PY'
import subprocess, sys, time
d = sys.argv[1]
def t(name, cmd):
    s = time.time(); r = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    print(f"BENCH {name} {int((time.time()-s)*1000)}" + ("" if r.returncode == 0 else f" FAILED({r.returncode})"))
import os
# never touch the user's real config, cache or state (the CLI also runs the one-time name migration)
for var, sub in (("XDG_STATE_HOME", "state"), ("XDG_CONFIG_HOME", "config"), ("XDG_CACHE_HOME", "cache")):
    os.environ[var] = f"{d}/{sub}"
q = "./target/release/koffer"
t("cli_list_flat_zip", [q, "l", f"{d}/flat.zip"])
t("cli_test_flat_zip", [q, "t", "-q", f"{d}/flat.zip"])
t("cli_extract_flat_zip", [q, "x", "-q", "-y", f"{d}/flat.zip", f"{d}/x1"])
t("cli_list_tree_tgz", [q, "l", f"{d}/tree.tar.gz"])
t("cli_extract_tree_tgz", [q, "x", "-q", "-y", f"{d}/tree.tar.gz", f"{d}/x2"])
PY
QT_QPA_PLATFORM=offscreen QT_FORCE_STDERR_LOGGING=1 XDG_CONFIG_HOME="$DIR/config" XDG_CACHE_HOME="$DIR/cache" XDG_STATE_HOME="$DIR/state" \
    timeout 600 ./target/release/koffer --bench "$DIR" 2>&1 | sed -n 's/^qml: //p' >>"$LOG" || true
cat "$LOG"
if [ "${1:-}" = "--check" ]; then
    fail=0
    while read -r name limit; do
        case "$name" in ''|'#'*) continue ;; esac
        got=$(awk -v n="$name" '$1=="BENCH" && $2==n {print $3}' "$LOG")
        if [ -z "$got" ]; then echo "missing measurement: $name" >&2; fail=1
        elif [ "$got" -gt "$limit" ]; then echo "too slow: $name ${got} ms > ${limit} ms" >&2; fail=1; fi
    done < scripts/bench-limits.txt
    grep -q "FAILED" "$LOG" && { echo "a benchmark step failed" >&2; fail=1; }
    [ $fail -eq 0 ] && echo "benchmark within limits"
    exit $fail
fi

#!/usr/bin/env sh
# Seeds the cargo-fuzz corpus of one target with the repository's own mesh fixtures.
#   scripts/fuzz-seed.sh <target>      (stl, obj, ply or import)
# The parser targets read their first byte as the streaming chunk size, so their seeds get one
# byte (63 + 1 = 64-byte chunks) in front of the file. Files above 16 KiB are skipped: they
# exceed the fuzzers' -max_len and would only slow the run down.
set -eu
target=$1
root=$(cd "$(dirname "$0")/.." && pwd)
out="$root/fuzz/corpus/$target"
mkdir -p "$out"
case $target in
  import) ext=stl; prefix= ;;
  stl | obj | ply) ext=$target; prefix='?' ;;
  *) echo "unknown fuzz target: $target" >&2; exit 2 ;;
esac
for f in "$root"/plugin/revmesh/tests/*."$ext" "$root"/examples/*."$ext"; do
  [ -f "$f" ] || continue
  [ "$(wc -c < "$f")" -le 16384 ] || continue
  { printf '%s' "$prefix"; cat "$f"; } > "$out/seed-$(basename "$f")"
done
ls "$out" | wc -l

#!/bin/sh
# The cost gate: instructions per block of the cases in cost-baseline.txt (tests/cost-a53.sh). A case fails when it
# costs more than 2 % over its baseline, the tolerance of the C++ build's gate; one cheaper by more than 2 % passes and
# says the baseline is stale. A case missing from the output fails.
#   tests/cost-gate.sh <image>             check
#   tests/cost-gate.sh <image> --update    rewrite the baseline from a fresh count
# The baseline is counted by the Rust 1.95 toolchain on arm64 Linux (rust:1.95-bookworm, glibc 2.36 maths) for
# -C target-cpu=cortex-a53; other toolchains or maths libraries count differently.
set -e
here=$(cd "$(dirname "$0")" && pwd)
jobs=$(mktemp)
grep -v '^#' "$here/cost-baseline.txt" | grep . | cut -d' ' -f1,3- > "$jobs"
"$here/cost-a53.sh" "$1" "$jobs" > "$jobs.out"
fail=0
if [ "$2" = --update ]; then
  { grep '^#' "$here/cost-baseline.txt"
    while read -r label n _; do echo "$label $n $(grep "^$label " "$jobs" | cut -d' ' -f2-)"; done < "$jobs.out"
  } > "$here/cost-baseline.new"
  mv "$here/cost-baseline.new" "$here/cost-baseline.txt"
else
  while read -r label n _; do
    want=$(awk -v l="$label" '$1 == l {print $2}' "$here/cost-baseline.txt")
    if [ $((n * 100)) -gt $((want * 102)) ]; then
      echo "$label: $n instructions per block, baseline $want: FAIL"
      fail=1
    elif [ $((n * 100)) -lt $((want * 98)) ]; then
      echo "$label: $n instructions per block, baseline $want: cheaper by more than 2 %, refresh the baseline"
    else
      echo "$label: $n instructions per block, baseline $want"
    fi
  done < "$jobs.out"
  [ "$(wc -l < "$jobs.out")" -eq "$(wc -l < "$jobs")" ] || { echo "cases missing"; fail=1; }
fi
rm -f "$jobs" "$jobs.out"
exit $fail

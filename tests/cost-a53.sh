#!/bin/sh
# Instructions per 128-frame block of plugin modes on the device's CPU class (4-core Cortex-A53): builds
# plugin/examples/cost.rs for -C target-cpu=cortex-a53 in an arm64 Linux container (rust:1.95-bookworm) and counts the
# instructions of cost_run() with callgrind in a second one (<image>: Ubuntu 24.04 arm64 with valgrind).
# The difference method: each case runs for 50 and for 250 blocks, and the cost of a block is the difference of the two
# counts over 200, so nothing that happens once (the first call, lazy tables) is in it.
#   tests/cost-a53.sh <image> <jobs file>
# Each line of the jobs file: <label> <plugin-id> <rate> <signal|low|full|silence> ["Module/Name=value" ...]
# Prints "<label> <instructions per block> instructions per block" in the jobs file's order.
set -e
repo=$(cd "$(dirname "$0")/.." && pwd)
jobs=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
# DOCKER: the docker command (a lock wrapper on a shared machine); default plain docker.
# create + start, not run: `docker run` hangs on some Docker Desktop installs.
DOCKER=${DOCKER:-docker}
dk() {
  c=$($DOCKER create --memory 16g --platform linux/arm64 "$@") || return 1
  $DOCKER start -a "$c" </dev/null
  r=$?
  $DOCKER rm -f "$c" >/dev/null
  return $r
}
dk -v "$repo:/src" -v oscairn-cost-registry:/usr/local/cargo/registry -v oscairn-cost-git:/usr/local/cargo/git \
  -e CARGO_TARGET_DIR=/src/target/cost-a53 -e RUSTFLAGS="-C target-cpu=cortex-a53" -w /src \
  rust:1.95-bookworm cargo build --release -p oscairn-effects --example cost >&2
run='
set -e
W=$(mktemp -d)
count() { # out id rate blocks sig args...
  o=$1; shift
  valgrind --tool=callgrind --toggle-collect="*cost_run*" --callgrind-out-file=$o.cg /src/target/cost-a53/release/examples/cost "$@" >/dev/null 2>$o.err </dev/null
  callgrind_annotate $o.cg 2>/dev/null | awk "/PROGRAM TOTALS/ {gsub(\",\",\"\",\$1); print \$1}" > $o
}
i=0
while read -r label id rate sig rest; do
  [ -z "$label" ] && continue
  i=$((i + 1))
  eval "set -- $rest"
  ( count $W/$i.a "$id" "$rate" 50 "$sig" "$@"; count $W/$i.b "$id" "$rate" 250 "$sig" "$@"
    echo "$label $(( ($(cat $W/$i.b) - $(cat $W/$i.a)) / 200 )) instructions per block" > $W/$i.out ) &
  [ $((i % ${JOBS:-8})) -eq 0 ] && wait
done < /jobs.txt
wait
for k in $(seq 1 $i); do cat $W/$k.out; done
rm -rf $W
'
dk -v "$repo:/src:ro" -v "$jobs:/jobs.txt:ro" "$1" sh -c "$run"

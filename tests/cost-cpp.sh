#!/bin/sh
# The C++ build's cost, counted the way tests/cost-a53.sh counts the Rust one: its tools/OscairnEffectsCost.cpp built
# for -mcpu=cortex-a53, callgrind over cost_run() only, each case at 50 and at 250 blocks, the difference over 200.
# The C++ cost-a53.sh counts one run of 200 blocks without subtracting; the two agree to a few instructions.
#   tests/cost-cpp.sh <image> <C++ checkout> <tag, e.g. oscairn-v0.3.9> <jobs file>
# The jobs file is tests/cost-cases.txt's format. Chorus A's parameters are "Chorus A/..." there, the Rust ones
# "Yamaha G Chorus/...": give this script the names of the C++ build. The signal "mono" (both channels equal, which
# the C++ tool lacks: its right channel is the inverted left, which an effect summing its inputs turns into silence)
# is added to a copy of the tool; the checkout is only read. DOCKER names the docker command (default docker).
set -e
src=$(mktemp -d)
git -C "$2" archive "$3" | tar -x -C "$src"
jobs=$(cd "$(dirname "$4")" && pwd)/$(basename "$4")
DOCKER=${DOCKER:-docker}
run='
set -e
cmake -S /src -B /src/build -DSST_EFFECTS_BUILD_OSCAIRN=ON >/tmp/cmake.log 2>&1 || { tail -20 /tmp/cmake.log >&2; exit 1; }
S=/src D=/src/build/_deps
T=/src/src/oscairn-clap/tools/OscairnEffectsCost.cpp
sed -i "s|r\[i\] = gain ? -l\[i\] : 0.f;|r[i] = gain ? (mono ? l[i] : -l[i]) : 0.f;|; s|^constexpr uint32_t frames = 128;|static bool mono = false;\nconstexpr uint32_t frames = 128;|; s|const std::string sig = argv\[4\];|const std::string sig = argv[4];\n    mono = sig == \"mono\";|" $T
I="-I$S/src/oscairn-clap -I$S/libs/oscairn-clap/include -I$D/clap-src/include -I$D/simde-src -I$D/sst-basic-blocks-src/include -I$D/sst-basic-blocks-src/libs -I$D/sst-filters-src/include -I$D/sst-waveshapers-src/include -I$D/fmt-src/include -I$S/include"
F="-O3 -std=gnu++20 -mcpu=cortex-a53 -DNDEBUG -D_USE_MATH_DEFINES=1 -DFMT_HEADER_ONLY -DSST_CPPUTILS_UNAVAILABLE=1"
W=$(mktemp -d)
g++ $F $I -o $W/cost $T $S/src/oscairn-clap/OscairnEffects.cpp -lpthread
count() { # out blocks id rate sig args...
  o=$1; n=$2; shift 2
  valgrind --tool=callgrind --toggle-collect=cost_run --callgrind-out-file=$o.cg $W/cost "$1" "$2" $n "$3" "${@:4}" >/dev/null 2>&1 </dev/null
  callgrind_annotate $o.cg 2>/dev/null | awk "/PROGRAM TOTALS/ {gsub(\",\",\"\",\$1); print \$1}" > $o
}
i=0
while read -r label id rate sig rest; do
  [ -z "$label" ] && continue
  i=$((i + 1))
  eval "set -- $rest"
  ( count $W/$i.a 50 "$id" "$rate" "$sig" "$@"; count $W/$i.b 250 "$id" "$rate" "$sig" "$@"
    echo "$label $(( ($(cat $W/$i.b) - $(cat $W/$i.a)) / 200 )) instructions per block" > $W/$i.out ) &
  [ $((i % ${JOBS:-8})) -eq 0 ] && wait
done < /jobs.txt
wait
for k in $(seq 1 $i); do cat $W/$k.out; done
'
c=$($DOCKER create --memory 16g --platform linux/arm64 -v "$src:/src" -v "$jobs:/jobs.txt:ro" "$1" bash -c "$run")
$DOCKER start -a "$c" </dev/null
r=$?
$DOCKER rm -f "$c" >/dev/null
rm -rf "$src"
exit $r

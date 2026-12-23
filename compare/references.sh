#!/bin/sh
# Fetches the C++ builds the ports are compared against into <dir>: the published Effects build for <platform>
# (checked against compare/reference.txt) and Oscairn Delay, built from oscairn/oscairn plugins/delay/delay.cpp at
# the delay-rev commit pinned in compare/reference.txt. Needs gh, git and a C++ compiler.
#   compare/references.sh <platform> <dir>
set -eu
platform=$1 dir=$2
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$dir"
tag=$(awk '$1 == "tag" { print $2 }' "$here/reference.txt")
want=$(awk -v p="$platform" '$1 == p { print $2 }' "$here/reference.txt")
[ -n "$want" ] || { echo "no reference build for $platform" >&2; exit 1; }
gh release download "$tag" -R oscairn/sst-effects -p "oscairn-effects-$platform.clap" -D "$dir" --clobber
got=$( (sha256sum "$dir/oscairn-effects-$platform.clap" 2>/dev/null || shasum -a 256 "$dir/oscairn-effects-$platform.clap") | cut -d' ' -f1)
[ "$got" = "$want" ] || { echo "oscairn-effects-$platform.clap: sha256 $got, want $want" >&2; exit 1; }
rev=$(awk '$1 == "delay-rev" { print $2 }' "$here/reference.txt")
[ -n "$rev" ] || { echo "no delay-rev in reference.txt" >&2; exit 1; }
src="$dir/oscairn-src"
if [ ! -d "$src" ]; then
  git init -q "$src"
  git -C "$src" remote add origin https://github.com/oscairn/oscairn
  git -C "$src" sparse-checkout set plugins/delay core/clap-host/third_party/clap/include core/clap-ext/include
  git -C "$src" fetch -q --depth 1 origin "$rev"
  git -C "$src" checkout -q FETCH_HEAD
fi
${CXX:-c++} -std=c++20 -O2 -shared -fPIC -fvisibility=hidden -I"$src/core/clap-host/third_party/clap/include" \
  -I"$src/core/clap-ext/include" "$src/plugins/delay/delay.cpp" -o "$dir/oscairn-delay-$platform.clap"

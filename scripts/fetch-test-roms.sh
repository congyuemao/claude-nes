#!/usr/bin/env sh
# Downloads the public test ROM collections used by the scorecard, always the same versions.
# The ROMs belong to their respective authors and are not redistributed in this repository;
# tests/SOURCES.md says where each comes from.
#
# Usage: sh scripts/fetch-test-roms.sh [folder]        (default: test-roms next to this repository's files)
#
# Every file the tests use is compared with tests/inputs.sha256. A collection that is already there
# and right is left alone. Anything else, such as the rest of an interrupted download, is fetched
# again into a temporary folder and only takes its place once it is complete and right.
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
record=$here/tests/inputs.sha256
dest=${1:-$here/test-roms}
mkdir -p "$dest"
dest=$(cd "$dest" && pwd)

fail() {
  echo "fetch-test-roms: $*" >&2
  exit 1
}

# A folder of this run's own, on the same disk as the destination.
work=$(mktemp -d "$dest/.download.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM

sha256sums() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

# same_as_recorded <collection> <folder>: every file of <collection> in the record is in <folder>
# and has the recorded contents. Prints the ones that don't.
same_as_recorded() {
  sed -n "s|^\([0-9a-f]\{64\}\) [ *]\.\./test-roms/$1/|\1  |p" "$record" >"$work/sums"
  [ -s "$work/sums" ] || fail "$record has no file of $1"
  if ! report=$(cd "$2" 2>/dev/null && sha256sums -c "$work/sums" 2>&1); then
    printf '%s\n' "$report" | grep -v ': OK$' | sed 's/^/  /'
    return 1
  fi
}

# get <collection> <function that downloads it into "$work/new">
get() {
  if [ -d "$dest/$1" ]; then
    if same_as_recorded "$1" "$dest/$1" >"$work/wrong"; then
      echo "$1: already there"
      return
    fi
    echo "$1: incomplete or changed, downloading it again. The first differences:"
    head -n 3 "$work/wrong"
  else
    echo "$1: downloading"
  fi
  rm -rf "$work/new"
  mkdir "$work/new"
  "$2" || fail "$1: the download failed"
  same_as_recorded "$1" "$work/new" || fail "$1: these files are not the recorded ones, so nothing was changed"
  # The old folder may hold files of yours: it is put aside, not deleted.
  if [ -e "$dest/$1" ]; then
    old=$dest/$1.old
    n=1
    while [ -e "$old" ]; do
      n=$((n + 1))
      old=$dest/$1.old$n
    done
    mv "$dest/$1" "$old"
    echo "$1: the old folder is now $old"
  fi
  mv "$work/new" "$dest/$1"
}

# commit <repository> <commit>: the files of exactly this commit, byte for byte.
commit() {
  git init -q "$work/new" &&
    git -C "$work/new" config core.longpaths true &&
    git -C "$work/new" config core.autocrlf false &&
    git -C "$work/new" fetch -q --depth 1 "$1" "$2" &&
    git -C "$work/new" checkout -q --detach FETCH_HEAD &&
    [ "$(git -C "$work/new" rev-parse HEAD)" = "$2" ] &&
    rm -rf "$work/new/.git"
}

# file <address> <SHA-256> <path>
file() {
  curl -fsSL --retry 3 -o "$3" "$1" || return 1
  found=$(sha256sums <"$3" | cut -c1-64)
  [ "$found" = "$2" ] || fail "$1 has changed: SHA-256 $found instead of $2"
}

# unpack <archive.7z> <folder>. Of the programs called tar, only some can read this format.
unpack() {
  for tool in 7z 7zz 7za bsdtar tar /c/Windows/System32/tar.exe; do
    command -v "$tool" >/dev/null 2>&1 || continue
    case $tool in
      7z*) "$tool" x -y "-o$2" "$1" >/dev/null 2>&1 && return ;;
      *) "$tool" -xf "$1" -C "$2" >/dev/null 2>&1 && return ;;
    esac
  done
  fail "no program here can unpack a .7z file: install 7-Zip (7z) or bsdtar"
}

ntr() {
  commit https://github.com/christopherpow/nes-test-roms.git 95d8f621ae55cee0d09b91519a8989ae0e64753b
}

accuracycoin() {
  commit https://github.com/100thCoin/AccuracyCoin.git a4807f1cd4d0ef47e86a599b9acc04e5d09ab1b7
}

holy_mapperel() {
  file https://github.com/pinobatch/holy-mapperel/releases/download/v0.02/holy-mapperel-bin-0.02.7z \
    70f85671e21f293599baebb662faeb06a4c04e9c9ceb283d96d4197f09e4ce7a "$work/new/holy-mapperel-bin-0.02.7z" &&
    unpack "$work/new/holy-mapperel-bin-0.02.7z" "$work/new"
}

palette() {
  file http://www.slack.net/~ant/nes-hacks/full_nes_palette.nes \
    715494583c17c3884923e47032374da12f0a8aac3b5e68dc59a29fd02f005033 "$work/new/full_nes_palette.nes"
}

get ntr ntr
get accuracycoin accuracycoin
get holy-bin holy_mapperel
get extra palette
echo "test ROMs ready in $dest"

#!/usr/bin/env sh
# Downloads the public NES test ROM collection used by the scorecard.
# The ROMs belong to their respective authors and are not redistributed in this repository.
set -e
cd "$(dirname "$0")/.."
mkdir -p test-roms
if [ ! -d test-roms/ntr ]; then
  git -c core.longpaths=true clone --depth 1 https://github.com/christopherpow/nes-test-roms.git test-roms/ntr
  rm -rf test-roms/ntr/.git
fi
echo "test ROMs ready in test-roms/ntr"

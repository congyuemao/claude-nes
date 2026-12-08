#!/usr/bin/env sh
# Downloads the public test ROM collections used by the scorecard.
# The ROMs belong to their respective authors and are not redistributed in this repository.
set -e
cd "$(dirname "$0")/.."
mkdir -p test-roms
if [ ! -d test-roms/ntr ]; then
  git -c core.longpaths=true clone --depth 1 https://github.com/christopherpow/nes-test-roms.git test-roms/ntr
  rm -rf test-roms/ntr/.git
fi
if [ ! -d test-roms/accuracycoin ]; then
  git clone --depth 1 https://github.com/100thCoin/AccuracyCoin.git test-roms/accuracycoin
fi
if [ ! -d test-roms/holy-bin ]; then
  mkdir -p test-roms/holy-bin
  curl -sSL -o test-roms/holy-bin/holy.7z \
    https://github.com/pinobatch/holy-mapperel/releases/download/v0.02/holy-mapperel-bin-0.02.7z
  (cd test-roms/holy-bin && (7z x -y holy.7z >/dev/null || tar -xf holy.7z))
fi
if [ ! -f test-roms/extra/full_nes_palette.nes ]; then
  mkdir -p test-roms/extra
  curl -fsSL -o test-roms/extra/full_nes_palette.nes http://www.slack.net/~ant/nes-hacks/full_nes_palette.nes || true
fi
echo "test ROMs ready in test-roms/"

#!/usr/bin/env sh
# What building SDL3 from source needs on Debian and Ubuntu. X11, Wayland and
# audio are loaded at run time, so the player starts without any of them.
set -e
sudo apt-get update
sudo apt-get install -y cmake libx11-dev libxext-dev libxrandr-dev libxcursor-dev \
  libxi-dev libxss-dev libxfixes-dev libxtst-dev libxkbcommon-dev libwayland-dev wayland-protocols \
  libegl1-mesa-dev libgl1-mesa-dev libgles2-mesa-dev libdrm-dev libgbm-dev libasound2-dev \
  libpulse-dev libdbus-1-dev libudev-dev

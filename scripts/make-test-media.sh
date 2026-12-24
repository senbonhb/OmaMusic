#!/usr/bin/env bash
# Generates short test files with ffmpeg. Usage: make-test-media.sh [output-dir] [seconds]
set -euo pipefail

out=${1:-"$(dirname "$0")/../testdata"}
secs=${2:-8}
mkdir -p "$out"

ff() { ffmpeg -nostdin -hide_banner -loglevel error -y "$@"; }
tone() { printf 'sine=frequency=%s:sample_rate=%s:duration=%s' "$1" "$2" "$secs"; }
video="testsrc2=size=320x180:rate=25:duration=$secs"

ff -f lavfi -i "$(tone 440 44100)" -ac 2 -sample_fmt s16 "$out/cd.flac"
ff -f lavfi -i "$(tone 523 96000)" -ac 2 -sample_fmt s32 -bits_per_raw_sample 24 "$out/hires.flac"
ff -f lavfi -i "$(tone 659 44100)" -ac 2 -b:a 192k "$out/lossy.mp3"
ff -f lavfi -i "$video" -f lavfi -i "$(tone 330 48000)" -ac 2 \
  -c:v libx264 -pix_fmt yuv420p -c:a aac -shortest "$out/video-aac.mp4"
ff -f lavfi -i "$(tone 392 44100)" -ac 2 -c:a alac "$out/audio-alac.mp4"
ff -f lavfi -i "$video" -c:v libx264 -pix_fmt yuv420p "$out/video-only.mp4"
ff -f lavfi -i "$(tone 440 96000)" -ac 2 -c:a pcm_s24le "$out/hires.wav"
ff -f lavfi -i "$(tone 494 44100)" -ac 2 -c:a pcm_s16be "$out/cd.aiff"
ff -f lavfi -i "$(tone 587 44100)" -ac 2 -c:a libvorbis "$out/vorbis.ogg"
ff -f lavfi -i "$(tone 698 48000)" -ac 2 -c:a libopus "$out/opus.opus"
echo "test media written to $out"

#!/bin/sh
# Starts the debug app for recording README clips: its own home folder (so your
# library and settings are left alone), a pretend controller on USB, silent
# speakers, and a window that stays behind the others without taking focus.
#   tools/readme/film.sh <home>                     songs from the library
#   PALMSONG_BOT=15,40 tools/readme/film.sh <home>  a bot plays Play along
#   PALMSONG_FILM_SOUND=<file.f32> PALMSONG_FILM_SONG="Title|Artist|secs" \
#     tools/readme/film.sh <home>                   "Any sound": the file plays
#                                                   from a made-up Music app
# The .f32 is raw stereo float at the output's rate:
#   ffmpeg -i song.mp3 -f f32le -ar 48000 -ac 2 song.f32
# Build first with `cargo build -p palmsong`. Put the models in
# <home>/Library/Application Support/dev.emir.palmsong/models (a link is fine).
set -eu
home="$(cd "$1" && pwd)"
cd "$(dirname "$0")/../.."
pkill -f "^target/debug/palmsong" || true
sleep 1
HOME="$home" CFFIXED_USER_HOME="$home" PALMSONG_BACKGROUND=1 PALMSONG_FILM=1 PALMSONG_ALONE=1 \
  nohup target/debug/palmsong > "$home/film.log" 2>&1 &
echo "started; drive it with tools/dev.sh, record with target/rec palmsong <secs> <out.mov>"

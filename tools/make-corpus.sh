#!/usr/bin/env bash
# Builds the decode test corpus in testdata/corpus and writes manifest.json.
# Needs ffmpeg, lame and flac (brew install ffmpeg lame flac).
#
# Every file is a short synthetic signal with known content: left = 440 Hz,
# right = 660 Hz (multichannel files use one tone per channel), so the tests
# can check length, rate and channel mapping exactly.

set -euo pipefail
cd "$(dirname "$0")/.."
OUT=testdata/corpus
WORK=$OUT/.work
rm -rf "$OUT"
mkdir -p "$OUT" "$WORK"

for t in ffmpeg lame flac metaflac; do
  command -v $t >/dev/null || { echo "missing $t"; exit 1; }
done

FF="ffmpeg -hide_banner -loglevel error -y"
# flac warns about the LIST chunk ffmpeg writes into WAVs; it is harmless.
flacq() { flac --silent "$@" 2>/dev/null; }
DUR=4
ENTRIES=()

# entry FILE RATE CHANNELS FRAMES TOLERANCE LFREQ RFREQ [extra json]
entry() {
  local extra=${8:-}
  ENTRIES+=("{\"file\":\"$1\",\"rate\":$2,\"channels\":$3,\"frames\":$4,\"tolerance\":$5,\"lfreq\":$6,\"rfreq\":$7${extra:+,$extra}}")
}

# stereo_wav RATE CODEC NAME : L=440 R=660, DUR seconds
stereo_wav() {
  $FF -f lavfi -i "sine=f=440:d=$DUR:sample_rate=$1" -f lavfi -i "sine=f=660:d=$DUR:sample_rate=$1" \
    -filter_complex "[0][1]amerge=inputs=2,volume=0.9[a]" -map "[a]" -c:a "$2" "$WORK/$3.wav"
}

mono_wav() {
  $FF -f lavfi -i "sine=f=440:d=$DUR:sample_rate=$1" -af volume=0.9 -c:a "$2" "$WORK/$3.wav"
}

$FF -f lavfi -i "color=c=0x7744ff:s=64x64" -frames:v 1 "$WORK/cover.jpg"
$FF -f lavfi -i "color=c=0xff4477:s=48x48" -frames:v 1 "$WORK/cover.png"

# ---------- MP3 ----------
# MPEG-1 (32/44.1/48 kHz), MPEG-2 (16/22.05/24 kHz), MPEG-2.5 (8/11.025/12 kHz)
for r in 8000 11025 12000 16000 22050 24000 32000 44100 48000; do
  stereo_wav $r pcm_s16le "s16_$r"
done
mono_wav 44100 pcm_s16le mono_44100

khz() { awk "BEGIN{print $1/1000}"; }
mp3() { # NAME RATE LAME-ARGS...  (--resample pins the rate; LAME lowers it at low bitrates)
  local name=$1 rate=$2; shift 2
  lame --quiet --resample "$(khz "$rate")" "$@" "$WORK/s16_$rate.wav" "$OUT/$name.mp3"
}
# Gapless: LAME/Xing tag present -> exact length expected.
mp3 mp3_mpeg1_cbr128_44k 44100 -b 128
mp3 mp3_mpeg1_cbr320_48k 48000 -b 320
mp3 mp3_mpeg1_cbr96_32k 32000 -b 96
mp3 mp3_mpeg1_vbr_v0_44k 44100 -V 0
mp3 mp3_mpeg1_vbr_v9_48k 48000 -V 9
mp3 mp3_mpeg1_abr160_44k 44100 --abr 160
mp3 mp3_mpeg2_cbr64_24k 24000 -b 64
mp3 mp3_mpeg2_vbr_v4_22k 22050 -V 4
mp3 mp3_mpeg25_cbr32_12k 12000 -b 32
mp3 mp3_mpeg25_vbr_v5_11k 11025 -V 5
mp3 mp3_mpeg25_cbr64_8k 8000 -b 64
for n in mp3_mpeg1_cbr128_44k:44100 mp3_mpeg1_cbr320_48k:48000 mp3_mpeg1_cbr96_32k:32000 \
         mp3_mpeg1_vbr_v0_44k:44100 mp3_mpeg1_vbr_v9_48k:48000 mp3_mpeg1_abr160_44k:44100 \
         mp3_mpeg2_cbr64_24k:24000 mp3_mpeg2_vbr_v4_22k:22050 \
         mp3_mpeg25_cbr32_12k:12000 mp3_mpeg25_vbr_v5_11k:11025 mp3_mpeg25_cbr64_8k:8000; do
  f=${n%%:*}; r=${n##*:}
  entry "$f.mp3" $r 2 $((r * DUR)) 0 440 660 '"gapless":true'
done
# Frames this small cannot hold a LAME tag, so no gapless info exists.
mp3 mp3_mpeg1_cbr32_32k_no_tag_room 32000 -b 32
entry mp3_mpeg1_cbr32_32k_no_tag_room.mp3 32000 2 $((32000 * DUR)) 2500 440 660
mp3 mp3_mpeg2_cbr8_16k_no_tag_room 16000 -b 8
entry mp3_mpeg2_cbr8_16k_no_tag_room.mp3 16000 2 $((16000 * DUR)) 2500 440 660
mp3 mp3_mpeg25_cbr8_8k_no_tag_room 8000 -b 8
entry mp3_mpeg25_cbr8_8k_no_tag_room.mp3 8000 2 $((8000 * DUR)) 2500 440 660
lame --quiet -b 96 -m m "$WORK/mono_44100.wav" "$OUT/mp3_mono_cbr96_44k.mp3"
entry mp3_mono_cbr96_44k.mp3 44100 1 $((44100 * DUR)) 0 440 440 '"gapless":true'
# No LAME/Xing tag: decoder cannot know delay/padding.
mp3 mp3_no_xing_tag_cbr192_44k 44100 -b 192 -t
entry mp3_no_xing_tag_cbr192_44k.mp3 44100 2 $((44100 * DUR)) 3500 440 660
# Tags: ID3v2 with cover art, ID3v1 only, both.
mp3 mp3_id3v2_cover 44100 -b 128 --id3v2-only --tt "Corpus Title" --ta "Corpus Artist" --tl "Corpus Album" --tn 7 --ti "$WORK/cover.jpg"
entry mp3_id3v2_cover.mp3 44100 2 $((44100 * DUR)) 0 440 660 '"title":"Corpus Title","artist":"Corpus Artist","cover":true'
mp3 mp3_id3v1_only 44100 -b 128 --id3v1-only --tt "V1 Title" --ta "V1 Artist"
entry mp3_id3v1_only.mp3 44100 2 $((44100 * DUR)) 0 440 660 '"title":"V1 Title"'
mp3 mp3_id3v1_and_v2 44100 -b 128 --add-id3v2 --tt "Both Title" --ta "Both Artist"
entry mp3_id3v1_and_v2.mp3 44100 2 $((44100 * DUR)) 0 440 660 '"title":"Both Title"'
# Unicode tag (Turkish characters).
# Unicode tags (Turkish characters): ID3v2.4 UTF-8 and ID3v2.3 UTF-16, written by ffmpeg.
$FF -i "$OUT/mp3_mpeg1_cbr128_44k.mp3" -c copy -id3v2_version 4 -metadata title="Şımarık Çiçek Ğüİö" -metadata artist="Tarkan" "$OUT/mp3_unicode_id3v24.mp3"
entry mp3_unicode_id3v24.mp3 44100 2 $((44100 * DUR)) 2500 440 660 '"title":"Şımarık Çiçek Ğüİö","artist":"Tarkan"'
$FF -i "$OUT/mp3_mpeg1_cbr128_44k.mp3" -c copy -id3v2_version 3 -metadata title="Gülümse Kaderine ✨" "$OUT/mp3_unicode_id3v23.mp3"
entry mp3_unicode_id3v23.mp3 44100 2 $((44100 * DUR)) 2500 440 660 '"title":"Gülümse Kaderine ✨"'

# Gapless pair: one continuous sweep split in two, both encoded VBR.
$FF -f lavfi -i "sine=f=200:d=4:sample_rate=44100" -af "volume=0.8,aformat=channel_layouts=stereo" -c:a pcm_s16le "$WORK/gl_full.wav"
$FF -i "$WORK/gl_full.wav" -t 2 -c:a pcm_s16le "$WORK/gl_a.wav"
$FF -i "$WORK/gl_full.wav" -ss 2 -c:a pcm_s16le "$WORK/gl_b.wav"
lame --quiet -V 2 "$WORK/gl_a.wav" "$OUT/gapless_part1.mp3"
lame --quiet -V 2 "$WORK/gl_b.wav" "$OUT/gapless_part2.mp3"
entry gapless_part1.mp3 44100 2 88200 0 200 200 '"gapless":true'
entry gapless_part2.mp3 44100 2 88200 0 200 200 '"gapless":true'

# ---------- FLAC ----------
flac_from() { # NAME RATE CODEC [flac args...]
  local name=$1 rate=$2 codec=$3; shift 3
  stereo_wav $rate $codec "f_$name"
  flacq --best "$@" -o "$OUT/$name.flac" "$WORK/f_$name.wav"
}
for spec in "flac_s16_44100:44100:pcm_s16le:16" "flac_s16_48000:48000:pcm_s16le:16" \
            "flac_s24_88200:88200:pcm_s24le:24" "flac_s24_96000:96000:pcm_s24le:24" \
            "flac_s24_176400:176400:pcm_s24le:24" "flac_s24_192000:192000:pcm_s24le:24" \
            "flac_s32_48000:48000:pcm_s32le:32" "flac_s32_96000:96000:pcm_s32le:32" \
            "flac_s16_22050:22050:pcm_s16le:16" "flac_s16_32000:32000:pcm_s16le:16" \
            "flac_s24_64000:64000:pcm_s24le:24" "flac_s24_352800:352800:pcm_s24le:24" \
            "flac_u8_44100:44100:pcm_u8:8"; do
  IFS=: read -r name rate codec bits <<<"$spec"
  flac_from "$name" "$rate" "$codec"
  entry "$name.flac" $rate 2 $((rate * DUR)) 0 440 660 "\"bits\":$bits"
done
mono_wav 96000 pcm_s24le mono_96k
flacq -o "$OUT/flac_mono_s24_96000.flac" "$WORK/mono_96k.wav"
entry flac_mono_s24_96000.flac 96000 1 $((96000 * DUR)) 0 440 440 '"bits":24'

# Multichannel: 5.1 (FL 300, FR 500, FC 700, LFE 50, BL 900, BR 1100) and quad.
$FF -f lavfi -i "sine=f=300:d=$DUR:sample_rate=48000" -f lavfi -i "sine=f=500:d=$DUR:sample_rate=48000" \
    -f lavfi -i "sine=f=700:d=$DUR:sample_rate=48000" -f lavfi -i "sine=f=50:d=$DUR:sample_rate=48000" \
    -f lavfi -i "sine=f=900:d=$DUR:sample_rate=48000" -f lavfi -i "sine=f=1100:d=$DUR:sample_rate=48000" \
    -filter_complex "[0][1][2][3][4][5]join=inputs=6:channel_layout=5.1(side):map=0.0-FL|1.0-FR|2.0-FC|3.0-LFE|4.0-SL|5.0-SR[a]" -map "[a]" -c:a pcm_s24le "$WORK/ch51.wav"
flacq --channel-map=none -o "$OUT/flac_51_s24_48000.flac" "$WORK/ch51.wav" 2>/dev/null \
  || flacq -o "$OUT/flac_51_s24_48000.flac" "$WORK/ch51.wav"
entry flac_51_s24_48000.flac 48000 6 $(soxi -s "$WORK/ch51.wav") 0 300 500 '"bits":24,"lfe":50'
$FF -f lavfi -i "sine=f=300:d=$DUR:sample_rate=44100" -f lavfi -i "sine=f=500:d=$DUR:sample_rate=44100" \
    -f lavfi -i "sine=f=900:d=$DUR:sample_rate=44100" -f lavfi -i "sine=f=1100:d=$DUR:sample_rate=44100" \
    -filter_complex "[0][1][2][3]join=inputs=4:channel_layout=quad:map=0.0-FL|1.0-FR|2.0-BL|3.0-BR[a]" -map "[a]" -c:a pcm_s16le "$WORK/quad.wav"
flacq -o "$OUT/flac_quad_s16_44100.flac" "$WORK/quad.wav"
entry flac_quad_s16_44100.flac 44100 4 $(soxi -s "$WORK/quad.wav") 0 300 500 '"bits":16'

# Vorbis comments + picture.
flacq -T "TITLE=Flac Title" -T "ARTIST=Flac Artist" -T "ALBUM=Flac Album" -T "TRACKNUMBER=3" \
  --picture="$WORK/cover.png" -o "$OUT/flac_tags_cover.flac" "$WORK/s16_44100.wav"
entry flac_tags_cover.flac 44100 2 $((44100 * DUR)) 0 440 660 '"title":"Flac Title","artist":"Flac Artist","cover":true'

# Embedded cue sheet (CUESHEET metadata block) on a CD-DA stream: 3 tracks.
DURCD=12
$FF -f lavfi -i "sine=f=440:d=$DURCD:sample_rate=44100" -f lavfi -i "sine=f=660:d=$DURCD:sample_rate=44100" \
  -filter_complex "[0][1]amerge=inputs=2,volume=0.9[a]" -map "[a]" -c:a pcm_s16le "$WORK/cd.wav"
cat > "$WORK/cd.cue" <<'CUE'
PERFORMER "Cue Artist"
TITLE "Cue Album"
FILE "cd.wav" WAVE
  TRACK 01 AUDIO
    TITLE "First"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "Second"
    INDEX 01 00:04:00
  TRACK 03 AUDIO
    TITLE "Third"
    INDEX 01 00:08:30
CUE
flacq --cuesheet="$WORK/cd.cue" -o "$OUT/flac_cuesheet_block.flac" "$WORK/cd.wav"
entry flac_cuesheet_block.flac 44100 2 $((44100 * DURCD)) 0 440 660 '"chapters":3'
# Text cue sheet in a CUESHEET Vorbis comment (common rip style).
flacq -o "$OUT/flac_cuesheet_tag.flac" "$WORK/cd.wav"
metaflac --set-tag-from-file="CUESHEET=$WORK/cd.cue" "$OUT/flac_cuesheet_tag.flac"
entry flac_cuesheet_tag.flac 44100 2 $((44100 * DURCD)) 0 440 660 '"chapters":3'

# ---------- Other formats ----------
stereo_wav 44100 pcm_s16le o_wav16 && cp "$WORK/o_wav16.wav" "$OUT/wav_s16_44100.wav"
entry wav_s16_44100.wav 44100 2 $((44100 * DUR)) 0 440 660
stereo_wav 96000 pcm_s24le o_wav24 && cp "$WORK/o_wav24.wav" "$OUT/wav_s24_96000.wav"
entry wav_s24_96000.wav 96000 2 $((96000 * DUR)) 0 440 660
stereo_wav 48000 pcm_f32le o_wavf && cp "$WORK/o_wavf.wav" "$OUT/wav_f32_48000.wav"
entry wav_f32_48000.wav 48000 2 $((48000 * DUR)) 0 440 660
$FF -i "$WORK/s16_44100.wav" -c:a pcm_s16be "$OUT/aiff_s16_44100.aiff"
entry aiff_s16_44100.aiff 44100 2 $((44100 * DUR)) 0 440 660
$FF -i "$WORK/f_flac_s24_96000.wav" -c:a pcm_s24be "$OUT/aiff_s24_96000.aif"
entry aiff_s24_96000.aif 96000 2 $((96000 * DUR)) 0 440 660
# AAC in MP4: no gapless in symphonia's MP4 reader, priming frames remain.
$FF -i "$WORK/s16_44100.wav" -c:a aac -b:a 192k "$OUT/m4a_aac_44100.m4a"
entry m4a_aac_44100.m4a 44100 2 $((44100 * DUR)) 2200 440 660
$FF -i "$WORK/s16_48000.wav" -c:a aac -b:a 128k -metadata title="Aac Title" "$OUT/m4a_aac_48000_tagged.m4a"
entry m4a_aac_48000_tagged.m4a 48000 2 $((48000 * DUR)) 2200 440 660 '"title":"Aac Title"'
$FF -i "$WORK/s16_44100.wav" -c:a alac "$OUT/m4a_alac_s16_44100.m4a"
entry m4a_alac_s16_44100.m4a 44100 2 $((44100 * DUR)) 4096 440 660
$FF -i "$WORK/f_flac_s24_96000.wav" -c:a alac "$OUT/m4a_alac_s24_96000.m4a"
entry m4a_alac_s24_96000.m4a 96000 2 $((96000 * DUR)) 4096 440 660
if $FF -i "$WORK/s16_44100.wav" -c:a libvorbis -q:a 5 "$OUT/ogg_vorbis_44100.ogg" 2>/dev/null; then :; else
  $FF -i "$WORK/s16_44100.wav" -c:a vorbis -strict -2 "$OUT/ogg_vorbis_44100.ogg"
fi
entry ogg_vorbis_44100.ogg 44100 2 $((44100 * DUR)) 2048 440 660

# ---------- Damaged and unsupported ----------
: > "$OUT/bad_empty.mp3"
entry bad_empty.mp3 0 0 0 0 0 0 '"expect_error":true'
printf 'this is not audio\n%.0s' {1..200} > "$OUT/bad_text.flac"
entry bad_text.flac 0 0 0 0 0 0 '"expect_error":true'
head -c 5000 /dev/urandom > "$OUT/bad_random.mp3"
entry bad_random.mp3 0 0 0 0 0 0 '"expect_error_or_partial":true'
SZ=$(stat -f%z "$OUT/flac_s16_44100.flac"); head -c $((SZ * 2 / 5)) "$OUT/flac_s16_44100.flac" > "$OUT/bad_truncated.flac"
entry bad_truncated.flac 44100 2 0 0 0 0 '"partial":true'
SZ=$(stat -f%z "$OUT/mp3_mpeg1_cbr128_44k.mp3"); head -c $((SZ / 2)) "$OUT/mp3_mpeg1_cbr128_44k.mp3" > "$OUT/bad_truncated.mp3"
entry bad_truncated.mp3 44100 2 0 0 0 0 '"partial":true'
cp "$OUT/mp3_mpeg1_cbr320_48k.mp3" "$OUT/bad_garbage_middle.mp3"
SZ=$(stat -f%z "$OUT/bad_garbage_middle.mp3")
head -c 3000 /dev/urandom | dd of="$OUT/bad_garbage_middle.mp3" bs=1 seek=$((SZ / 2)) conv=notrunc 2>/dev/null
entry bad_garbage_middle.mp3 48000 2 $((48000 * DUR)) 4800 0 0 '"partial":true'

rm -rf "$WORK"
{
  echo "["
  for i in "${!ENTRIES[@]}"; do
    sep=","; [[ $i -eq $((${#ENTRIES[@]} - 1)) ]] && sep=""
    echo "  ${ENTRIES[$i]}$sep"
  done
  echo "]"
} > "$OUT/manifest.json"
echo "corpus: $(ls "$OUT" | wc -l | tr -d ' ') files in $OUT ($(du -sh "$OUT" | cut -f1))"

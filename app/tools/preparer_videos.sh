#!/usr/bin/env bash
# Copie les séquences du portail dans ui/video/ et, sur Mac, fabrique la version HEVC avec alpha (.mov).
#   tools/preparer_videos.sh [dossier source]     (par défaut ~/Downloads/Portail_Hextech)
# Windows (WebView2) lit les .webm VP9 transparents ; Mac (WKWebView) ne garde la transparence
# qu'en HEVC avec alpha. Les animations ne sont pas retouchées : seul le format change.
set -euo pipefail
SRC="${1:-$HOME/Downloads/Portail_Hextech}"
DST="$(cd "$(dirname "$0")/.." && pwd)/ui/video"
mkdir -p "$DST"
cp "$SRC/portail_e3_reperes.json" "$DST/"
for s in 1_intro 2_attente_boucle 3_accepte 4_refuse 5_timeout; do
  f="portail_e3_${s}_transparent"
  cp "$SRC/$f.webm" "$DST/$f.webm"
  if [[ "$(uname)" == "Darwin" ]]; then
    echo "HEVC alpha : $f.mov"
    # libvpx-vp9 en décodage, sinon ffmpeg perd le canal alpha du WebM.
    # Le WebM est en alpha « droit » ; WebKit lit l'alpha HEVC comme prémultiplié :
    # sans premultiply, les bords semi-transparents (halo doré) ressortent blanchâtres et crénelés.
    ffmpeg -v error -y -c:v libvpx-vp9 -i "$DST/$f.webm" -an -vf "format=rgba,premultiply=inplace=1" \
      -c:v hevc_videotoolbox -alpha_quality 1 -b:v 10M -tag:v hvc1 -pix_fmt bgra "$DST/$f.mov"
  fi
done
ls -lh "$DST"

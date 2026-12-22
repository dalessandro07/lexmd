#!/bin/bash
# Captura la ventana de lexmd-gui en un X virtual (para revisar el diseño).
# Uso: capture_gui.sh <binario> <png> <ancho> <alto> [argumentos de la app...]
set -u
export PATH="$HOME/.cargo/bin:$PATH"
APP="$1"
OUT="$2"
W="${3:-1000}"
H="${4:-780}"
shift 4 2>/dev/null || shift $#

# `pkill -x`: sólo por nombre de proceso. Con `-f` el patrón también coincide
# con la línea de comandos de quien llama al script.
pkill -x Xvfb 2>/dev/null
sleep 0.5
Xvfb :99 -screen 0 "${W}x${H}x24" >/tmp/xvfb.log 2>&1 &
XVFB_PID=$!
sleep 2
export DISPLAY=:99
export LIBGL_ALWAYS_SOFTWARE=1
"$APP" "$@" >/tmp/lexmd_gui_app.log 2>&1 &
APP_PID=$!
sleep "${ESPERA:-9}"
ffmpeg -y -loglevel error -f x11grab -video_size "${W}x${H}" -i :99 -frames:v 1 "$OUT"
RC=$?
kill $APP_PID 2>/dev/null
sleep 1
kill $XVFB_PID 2>/dev/null
echo "captura=$OUT rc=$RC"
tail -3 /tmp/lexmd_gui_app.log

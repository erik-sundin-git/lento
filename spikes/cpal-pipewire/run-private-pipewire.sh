#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Run the probe against a private, hardware-free PipeWire daemon (pw-private.conf).
# There is no session manager, so this script plays WirePlumber's part: it sets the
# default sink in the "default" metadata and links the probe's ports by hand.
# Usage (inside `nix develop`): run-private-pipewire.sh <probe-binary> <work-dir>
set -u
B=$1
W=$2
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$W"
# Unix socket paths are limited to 108 bytes, so the runtime dir must be short.
RT=$(mktemp -d "/run/user/$(id -u)/sdpw.XXXX")
export PIPEWIRE_RUNTIME_DIR="$RT"
export PIPEWIRE_CONFIG_DIR="$HERE/pwconf"   # client.conf: streams self-configure ports
timeout 60 pipewire -c "$HERE/pw-private.conf" > "$W/pw.log" 2>&1 &
PW=$!
trap 'kill $PW 2>/dev/null; sleep 0.2; rm -rf "$RT"' EXIT
sleep 0.5
pw-metadata 0 default.audio.sink '{ "name": "spike-sink-a" }' Spa:String:JSON > /dev/null
pw-metadata 0 default.configured.audio.sink '{ "name": "spike-sink-a" }' Spa:String:JSON > /dev/null

link_probe() {  # link every non-sink output port to $1's playback ports
  local sink=$1
  for i in 1 2 3 4 5 6 7 8 9 10; do
    outs=$(pw-link -o | grep -v -E "^spike-sink" || true)
    [ -n "$outs" ] && break
    sleep 0.1
  done
  fl=$(echo "$outs" | sed -n 1p)
  fr=$(echo "$outs" | sed -n 2p)
  pw-link "$fl" "$sink:playback_FL" 2>&1
  pw-link "$fr" "$sink:playback_FR" 2>&1
  echo "linked [$fl] [$fr] -> $sink"
}
unlink_all() { pw-link -o | grep -v -E "^spike-sink" | while read -r p; do pw-link -d "$p" "$1:playback_FL" 2>/dev/null; pw-link -d "$p" "$1:playback_FR" 2>/dev/null; done; }

echo "##### enum"
timeout 10 "$B" pipewire enum 2>&1 | grep -E "host|device|default|ch=2 .*F32"

for n in 0 256 512 1024; do
  echo "##### buf=$n"
  timeout 10 "$B" pipewire buf "$n" 1.5 > "$W/out.txt" 2>&1 &
  P=$!
  link_probe spike-sink-a > /dev/null
  wait $P
  grep -v "compiled hosts" "$W/out.txt"
done

echo "##### heavy 512 @ 120%"
timeout 10 "$B" pipewire heavy 512 120 2 > "$W/out.txt" 2>&1 &
P=$!; link_probe spike-sink-a > /dev/null; wait $P
grep -c "Xrun:" "$W/out.txt" | sed 's/^/xrun lines: /'
grep -E "consumption|max callback|all errors" "$W/out.txt"

# ALSA host -> pipewire-alsa plugin -> private daemon (what most distros ship).
PW_OUT=$(dirname "$(dirname "$(command -v pipewire)")")
ALSA_OUT=$(dirname "$(echo "$LD_LIBRARY_PATH" | tr : '\n' | grep alsa-lib | head -1)")
cat > "$W/asound.conf" <<EOC
</$ALSA_OUT/share/alsa/alsa.conf>
pcm_type.pipewire { lib "$PW_OUT/lib/alsa-lib/libasound_module_pcm_pipewire.so" }
ctl_type.pipewire { lib "$PW_OUT/lib/alsa-lib/libasound_module_ctl_pipewire.so" }
</$PW_OUT/share/alsa/alsa.conf.d/50-pipewire.conf>
</$PW_OUT/share/alsa/alsa.conf.d/99-pipewire-default.conf>
EOC
for n in 0 256 512 1024; do
  echo "##### alsa host via pipewire-alsa, buf=$n"
  ALSA_CONFIG_PATH="$W/asound.conf" DEVICE=alsa:pipewire timeout 10 "$B" alsa buf "$n" 1.5 > "$W/out.txt" 2>&1 &
  P=$!; link_probe spike-sink-a > /dev/null; wait $P
  grep -v "compiled hosts" "$W/out.txt" | grep -E "device|buffer_size|distinct|playback - |steady|interval|consumption|errors"
done
echo "##### alsa host via pipewire-alsa, heavy 512 @ 120%"
ALSA_CONFIG_PATH="$W/asound.conf" DEVICE=alsa:pipewire timeout 10 "$B" alsa heavy 512 120 2 > "$W/out.txt" 2>&1 &
P=$!; link_probe spike-sink-a > /dev/null; wait $P
grep -c "Xrun:" "$W/out.txt" | sed 's/^/xrun lines: /'
grep -E "consumption|max callback|all errors" "$W/out.txt"
echo "##### pipewire host heavy 512 @ 90%"
timeout 10 "$B" pipewire heavy 512 90 2 > "$W/out.txt" 2>&1 &
P=$!; link_probe spike-sink-a > /dev/null; wait $P
grep -E "consumption|max callback|all errors" "$W/out.txt"

echo "##### default change a->b, then sink b destroyed"
TIMELINE=1 timeout 10 "$B" pipewire buf 1024 4 > "$W/out.txt" 2>&1 &
P=$!; link_probe spike-sink-a
sleep 1.0
echo "t~1.5s: default.audio.sink := spike-sink-b, relink"
pw-metadata 0 default.audio.sink '{ "name": "spike-sink-b" }' Spa:String:JSON > /dev/null
unlink_all spike-sink-a; link_probe spike-sink-b
sleep 1.0
echo "t~2.5s: destroy spike-sink-b"
pw-cli destroy spike-sink-b 2>&1 | head -2
wait $P
grep -v "compiled hosts" "$W/out.txt" | grep -E "\[|t=|callbacks|errors"

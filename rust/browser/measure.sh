#!/bin/sh
# Usage: sudo sh measure.sh <pid>. PSS of that process and all its descendants, and whether any
# of them maps a Qt library.
pids=$1
todo=$1
while [ -n "$todo" ]; do
    next=""
    for pid in $todo; do
        next="$next $(pgrep -P "$pid" | tr '\n' ' ')"
    done
    todo=$(echo $next)
    pids="$pids $todo"
done
total=0
for pid in $pids; do
    pss=$(awk '/^Pss:/ {print $2}' "/proc/$pid/smaps_rollup" 2>/dev/null)
    [ -n "$pss" ] || continue
    name=$(basename "$(readlink "/proc/$pid/exe")")
    qt=$(grep -c 'libQt' "/proc/$pid/maps")
    printf '  %-20s pid %-6s PSS %4d MB  Qt mappings %s\n' "$name" "$pid" $((pss / 1024)) "$qt"
    total=$((total + pss))
done
printf '  total PSS %d MB\n' $((total / 1024))

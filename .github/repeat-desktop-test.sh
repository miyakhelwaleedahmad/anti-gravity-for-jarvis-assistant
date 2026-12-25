#!/usr/bin/env bash
# Runs desktopControlTest N times. For a failure: its reasons, and the state of the PC.
n=${1:-40}; bad=0
for i in $(seq 1 "$n"); do
  if ! pnpm test -- --only=desktopControlTest > out.log 2>&1; then
    bad=$((bad + 1))
    echo "=== RUN $i FAILED ==="
    grep -aE "FAIL|did not finish|BrowserAgent" out.log | cut -c1-400 | sort -u
    if command -v tasklist > /dev/null; then
      tasklist //FI "IMAGENAME eq chrome.exe" | tail -n +4 | wc -l | sed 's/^/chrome processes: /'
      powershell -NoProfile -Command "Get-CimInstance Win32_OperatingSystem | Select-Object FreePhysicalMemory,FreeVirtualMemory,LastBootUpTime | Format-List; Get-WinEvent -FilterHashtable @{LogName='Application';StartTime=(Get-Date).AddMinutes(-2);Level=1,2} -MaxEvents 5 -ErrorAction SilentlyContinue | Select-Object TimeCreated,ProviderName,Message | Format-List" | cut -c1-300
    fi
  fi
done
echo "=== EXPERIMENT: $n runs, $bad failed ==="

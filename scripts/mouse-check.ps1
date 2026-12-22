# The mouse check (owner's mouse investigation, 21 December 2026): with nothing typed, the person moves and clicks with
# the touchpad and then the external mouse, twice each, while EsyPilot records what its mouse hook and Raw Input see
# against Windows' own button state and pointer position and the test window's own record. Diagnostic only: nothing
# passes or fails. The check gets its own data folder, so nothing reaches the person's own EsyPilot data.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\mouse-check.ps1
param(
  [string] $Exe = 'D:\AI Projects\Tools\esypilot\target\release\esypilot.exe',
  [string] $Out = (Join-Path 'D:\AI Projects\Tools\esypilot\runs' ('mouse-check-' + (Get-Date -Format 'yyyyMMdd-HHmmss')))
)
$ErrorActionPreference = 'Stop'
$data = Join-Path $Out 'data'
New-Item -ItemType Directory -Force $data | Out-Null
$env:ESYPILOT_DATA_DIR = $data
$result = Join-Path $Out 'result.json'
$p = Start-Process -FilePath $Exe -ArgumentList '--mouse-check', "`"$result`"" -PassThru -Wait
if ($p.ExitCode -eq 5) { "EsyPilot refused to run the check: its data folder was missing or was your own EsyPilot folder." }
"Finished (exit code $($p.ExitCode)). Result: $result"
"Timeline: $(Join-Path $Out 'diagnostic.json')"

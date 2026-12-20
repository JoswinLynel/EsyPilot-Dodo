# The manual interruption test (Milestone 2 review): the person presses a key, clicks and moves the mouse while EsyPilot
# types into its own test window. The test gets its own data folder, so no database, permission or log reaches the
# person's own EsyPilot data; EsyPilot refuses to run a test without one.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\interrupt-test.ps1
param(
  [string] $Exe = 'D:\AI Projects\Tools\esypilot\target\release\esypilot.exe',
  [string] $Out = (Join-Path 'D:\AI Projects\Tools\esypilot\runs' ('manual-interrupt-' + (Get-Date -Format 'yyyyMMdd-HHmmss')))
)
$ErrorActionPreference = 'Stop'
$data = Join-Path $Out 'data'
New-Item -ItemType Directory -Force $data | Out-Null
$env:ESYPILOT_DATA_DIR = $data
$result = Join-Path $Out 'result.json'
$p = Start-Process -FilePath $Exe -ArgumentList '--interrupt-test', "`"$result`"" -PassThru -Wait
if ($p.ExitCode -eq 5) { "EsyPilot refused to run the test: its data folder was missing or was your own EsyPilot folder." }
"Finished (exit code $($p.ExitCode)). Result: $result"

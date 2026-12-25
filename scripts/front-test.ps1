# The window experiment (Milestone 4 plan, step 1): the person presses the shortcut and a button when asked, and EsyPilot
# notes when Windows lets it bring a window to the front. It only ever moves its own two test windows. The experiment
# gets its own data folder, so nothing reaches the person's own EsyPilot data. EsyPilot itself must be quit first,
# because both use the same shortcut.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\front-test.ps1
# -Rehearse <n>: n tries per case with nobody pressing anything, to try out the experiment itself.
param(
  [string] $Exe = 'D:\AI Projects\Tools\esypilot\target\release\esypilot.exe',
  [string] $Out = (Join-Path 'D:\AI Projects\Tools\esypilot\runs' ('front-test-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))),
  [int] $Rehearse = 0
)
$ErrorActionPreference = 'Stop'
$data = Join-Path $Out 'data'
New-Item -ItemType Directory -Force $data | Out-Null
$env:ESYPILOT_DATA_DIR = $data
if ($Rehearse) { $env:ESYPILOT_REHEARSE = $Rehearse } else { Remove-Item Env:ESYPILOT_REHEARSE -ErrorAction SilentlyContinue }
$result = Join-Path $Out 'result.json'
$p = Start-Process -FilePath $Exe -ArgumentList '--minimized', '--front-test', "`"$result`"" -PassThru -Wait
if ($p.ExitCode -eq 5) { "EsyPilot refused to run the check: its data folder was missing or was your own EsyPilot folder." }
"Finished (exit code $($p.ExitCode)). Result: $result"
if (Test-Path $result) { (Get-Content -Raw -Encoding UTF8 $result | ConvertFrom-Json).checks | ForEach-Object { "  $($_.name): $($_.detail)" } }

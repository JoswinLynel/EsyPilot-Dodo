# Real tasks with real Gemini: opens Excel and files, uses Calculator (Milestone 4 plan, step 7). Uses the person's key and
# costs money, at most -Most dollars. Gemini may never look into Excel, whose window holds the person's name. It starts only
# if Excel and Calculator are closed, works on files it makes itself, and closes without saving only what it started.
param([Parameter(Mandatory)] [string] $Exe, [Parameter(Mandatory)] [string] $Out, [Parameter(Mandatory)] [double] $Most, [int] $Times = 1)
$ErrorActionPreference = 'Stop'
if (Get-Process EXCEL, CalculatorApp -ErrorAction SilentlyContinue) { throw 'Excel or Calculator is open, so nothing was started.' }
if ((Test-Path $Out) -and (Get-ChildItem $Out)) { throw "$Out is not empty." }
$real = New-Item -ItemType Directory -Force (Join-Path $Out 'real')
$two = New-Item -ItemType Directory -Force (Join-Path $real 'Two')
$sheet = "Day,Hours,Note`r`nMonday,6.5,`r`nTuesday,8,`r`nWednesday,7,Dentist`r`nThursday,8,`r`nFriday,8,`r`nTotal,=SUM(B2:B6),`r`n"
foreach ($f in "$real\Timesheet 2026.csv", "$two\Timesheet 2025.csv", "$two\Timesheet 2026.csv") { Set-Content -Path $f -Value $sheet -NoNewline -Encoding ascii }
foreach ($p in @(@('Invoice May.pdf', 30), @('Invoice June.pdf', 2))) {
    $f = New-Item -ItemType File -Force (Join-Path $real $p[0])
    $f.LastWriteTime = (Get-Date).AddDays(-$p[1])
}
$env:ESYPILOT_DATA_DIR = (New-Item -ItemType Directory -Force (Join-Path $Out 'data')).FullName
try {
    $app = Start-Process -FilePath $Exe -ArgumentList @('--minimized', '--gemini-tasks', "`"$(Join-Path $Out 'out.json')`"", $Most.ToString([Globalization.CultureInfo]::InvariantCulture), 'low', $Times, 'real') -PassThru
    $app.WaitForExit()
} finally {
    # Both were closed before this test. An Excel that shows anything else than the test's own files is left open.
    Get-Process EXCEL -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -match '^((Timesheet 202[56]|Excel)( - Excel)?)?$' } | Stop-Process
    Get-Process CalculatorApp -ErrorAction SilentlyContinue | Stop-Process
}

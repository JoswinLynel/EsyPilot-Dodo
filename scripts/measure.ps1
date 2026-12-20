# Runs the self-test of a built esypilot.exe and samples its CPU and memory once a second, including its WebView2
# processes (every process started by EsyPilot, and theirs). Uses a scratch data folder, so the person's own settings
# are never touched. Usage: powershell -File scripts\measure.ps1 -Exe <path to esypilot.exe> -Out <folder>
# -Mode automation-test runs the Milestone 2 automation checks instead of the Milestone 1 self-test; add -RealApps for
# the step 9 checks on real File Explorer and Excel (owner's OK, 20 December 2026).
param([Parameter(Mandatory)] [string] $Exe, [Parameter(Mandatory)] [string] $Out, [ValidateSet('self-test', 'automation-test')] [string] $Mode = 'self-test', [switch] $RealApps)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$data = Join-Path $Out 'data'
New-Item -ItemType Directory -Force $data | Out-Null
$env:ESYPILOT_DATA_DIR = $data
$result = Join-Path $Out 'selftest.json'
$csv = Join-Path $Out 'samples.csv'
$cores = [Environment]::ProcessorCount

$argv = @("--$Mode", "`"$result`"")
if ($RealApps) { $argv += '--real-apps' } # Milestone 2 step 9: the test opens its own File Explorer window and Excel instance
$app = Start-Process -FilePath $Exe -ArgumentList $argv -PassThru
"unix_ms,cpu_pct_of_machine,working_set_mb,private_mb,processes" | Set-Content -Encoding ascii $csv
$last = @{}
$lastTime = Get-Date
while (-not $app.HasExited) {
    Start-Sleep -Milliseconds 1000
    $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId
    $tree = New-Object 'System.Collections.Generic.HashSet[int]'
    [void]$tree.Add($app.Id)
    do {
        $added = $false
        foreach ($p in $all) {
            if ($tree.Contains([int]$p.ParentProcessId) -and -not $tree.Contains([int]$p.ProcessId)) { [void]$tree.Add([int]$p.ProcessId); $added = $true }
        }
    } while ($added)
    $now = Get-Date
    $cpu = 0.0; $ws = 0; $priv = 0; $n = 0
    foreach ($id in $tree) {
        try { $p = Get-Process -Id $id -ErrorAction Stop } catch { continue }
        $n++
        $ws += $p.WorkingSet64
        $priv += $p.PrivateMemorySize64
        $t = $p.TotalProcessorTime.TotalMilliseconds
        if ($last.ContainsKey($id)) { $cpu += ($t - $last[$id]) }
        $last[$id] = $t
    }
    $elapsed = ($now - $lastTime).TotalMilliseconds
    $lastTime = $now
    $pct = [math]::Round(100.0 * $cpu / ($elapsed * $cores), 3)
    $unix = [DateTimeOffset]::new($now).ToUnixTimeMilliseconds()
    "$unix,$pct,$([math]::Round($ws / 1MB, 1)),$([math]::Round($priv / 1MB, 1)),$n" | Add-Content -Encoding ascii $csv
}
"exit code: $($app.ExitCode)"

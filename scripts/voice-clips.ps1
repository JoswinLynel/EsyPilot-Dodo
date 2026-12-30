# Speaks requests with this PC's own Windows voices (nothing is downloaded or recorded) as test clips for voice in:
# WAV files and, through EsyType's converter, the 16 kHz .f32 files that `esypilot --hear` and `--voice-test` read.
#   powershell -File scripts\voice-clips.ps1 -Out <folder> -Convert <EsyType>\bench\accuracy\convert.py
param([Parameter(Mandatory)] [string] $Out, [Parameter(Mandatory)] [string] $Convert)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$say = Get-Content (Join-Path $PSScriptRoot 'voice-clips.json') -Raw -Encoding UTF8 | ConvertFrom-Json
Add-Type -AssemblyName System.Speech
$voice = New-Object System.Speech.Synthesis.SpeechSynthesizer
function Speak($file, $words) { $voice.SetOutputToWaveFile((Join-Path $Out "$file.wav")); $voice.Speak($words); $voice.SetOutputToNull() }
foreach ($v in 'Hazel', 'David', 'Zira') {
  $voice.SelectVoice("Microsoft $v Desktop")
  foreach ($s in $say.requests) { Speak "$($v.ToLower())-$($s.id)" $s.ref }
}
$voice.SelectVoice('Microsoft Hazel Desktop')
foreach ($p in $say.panel.PSObject.Properties) { Speak $p.Name $p.Value }
python -I $Convert $Out

# Plays silence in a loop and writes what it does to a file, for e2e.ps1. Needs Windows PowerShell (powershell.exe).
param([string]$Out)
$null=[Windows.Media.Playback.MediaPlayer,Windows.Media.Playback,ContentType=WindowsRuntime]
$null=[Windows.Media.Core.MediaSource,Windows.Media.Core,ContentType=WindowsRuntime]
$null=[Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager,Windows.Media.Control,ContentType=WindowsRuntime]
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$wait=[System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
$all=$wait.MakeGenericMethod([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]).Invoke($null, @([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]::RequestAsync())).Result
foreach ($s in $all.GetSessions()) { if ("$($s.GetPlaybackInfo().PlaybackStatus)" -eq 'Playing') { Add-Content $Out 'others' } }
$wav="$Out.wav"; $rate=8000; $size=$rate*20
$b=[IO.BinaryWriter]::new([IO.File]::Create($wav))
$b.Write([Text.Encoding]::ASCII.GetBytes('RIFF')); $b.Write([int](36+$size)); $b.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt ')); $b.Write(16); $b.Write([int16]1); $b.Write([int16]1); $b.Write([int]$rate); $b.Write([int]$rate); $b.Write([int16]1); $b.Write([int16]8)
$b.Write([Text.Encoding]::ASCII.GetBytes('data')); $b.Write([int]$size); $b.Write([byte[]](,[byte]128*$size)); $b.Close()
$p=[Windows.Media.Playback.MediaPlayer]::new(); $p.IsLoopingEnabled=$true; $p.Source=[Windows.Media.Core.MediaSource]::CreateFromUri([Uri]$wav); $p.Play()
$last=''; $end=(Get-Date).AddSeconds(40)
while ((Get-Date) -lt $end) { $now="$($p.PlaybackSession.PlaybackState)"; if ($now -ne $last -and $now -in 'Playing','Paused') { Add-Content $Out $now; $last=$now }; Start-Sleep -Milliseconds 100 }

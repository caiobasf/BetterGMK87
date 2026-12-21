# Measures the app's CPU, memory, handles, network and disk use while idle (simulator, no keyboard needed).
# Usage: tools\measure_usage.ps1 -Exe path\to\gmk87-claude.exe -Out results.json [-UserPid <running app pid>]
# Scenarios: tray idle, window open on Lighting, tray with Claude Code events, and (optional) a running app.
param(
    [string]$Exe,
    [string]$Out,
    [int]$Warmup = 20,
    [int]$Seconds = 150,
    [int]$UserPid = 0
)

$cores = (Get-CimInstance Win32_ComputerSystem).NumberOfLogicalProcessors
$env:GMK87_PIPE = 'gmk87-perf'

function Io($id) {
    $w = Get-CimInstance Win32_Process -Filter "ProcessId=$id"
    [pscustomobject]@{ Read = [int64]$w.ReadTransferCount; Write = [int64]$w.WriteTransferCount }
}

function Measure-Process($id, $seconds, $tick) {
    $p = Get-Process -Id $id
    $io0 = Io $id
    $cpu0 = $p.TotalProcessorTime.TotalSeconds
    $t0 = Get-Date
    $prevCpu = $cpu0; $prevT = $t0
    $series = New-Object System.Collections.Generic.List[double]
    $ws = New-Object System.Collections.Generic.List[double]
    $priv = New-Object System.Collections.Generic.List[double]
    for ($i = 0; $i -lt $seconds; $i++) {
        if ($tick) { & $tick $i }
        Start-Sleep -Seconds 1
        $p.Refresh()
        $now = Get-Date
        $c = $p.TotalProcessorTime.TotalSeconds
        $series.Add((($c - $prevCpu) / ($now - $prevT).TotalSeconds) * 100)
        $prevCpu = $c; $prevT = $now
        $ws.Add($p.WorkingSet64 / 1MB)
        $priv.Add($p.PrivateMemorySize64 / 1MB)
    }
    $wall = ((Get-Date) - $t0).TotalSeconds
    $io1 = Io $id
    $sorted = $series | Sort-Object
    $p95 = $sorted[[math]::Min($sorted.Count - 1, [int][math]::Floor($sorted.Count * 0.95))]
    $conns = @(Get-NetTCPConnection -OwningProcess $id -ErrorAction SilentlyContinue).Count
    [pscustomobject]@{
        seconds         = [math]::Round($wall)
        cpu_core_avg    = [math]::Round((($p.TotalProcessorTime.TotalSeconds - $cpu0) / $wall) * 100, 2)
        cpu_total_avg   = [math]::Round((($p.TotalProcessorTime.TotalSeconds - $cpu0) / $wall) * 100 / $cores, 3)
        cpu_core_p95    = [math]::Round($p95, 1)
        cpu_core_peak   = [math]::Round(($series | Measure-Object -Maximum).Maximum, 1)
        ram_ws_avg_mb   = [math]::Round(($ws | Measure-Object -Average).Average, 1)
        ram_ws_max_mb   = [math]::Round(($ws | Measure-Object -Maximum).Maximum, 1)
        ram_priv_avg_mb = [math]::Round(($priv | Measure-Object -Average).Average, 1)
        threads         = $p.Threads.Count
        handles         = $p.HandleCount
        tcp_connections = $conns
        io_read_kb_s    = [math]::Round(($io1.Read - $io0.Read) / 1KB / $wall, 2)
        io_write_kb_s   = [math]::Round(($io1.Write - $io0.Write) / 1KB / $wall, 2)
        logical_cores   = $cores
    }
}

function Run-Scenario($name, $argList, $tick) {
    $proc = Start-Process $Exe -ArgumentList $argList -PassThru
    try {
        Start-Sleep -Seconds $Warmup
        $proc.Refresh()
        if ($proc.HasExited) { return [pscustomobject]@{ scenario = $name; error = 'exited early' } }
        $m = Measure-Process $proc.Id $Seconds $tick
        $m | Add-Member -NotePropertyName scenario -NotePropertyValue $name -PassThru
    } finally {
        Stop-Process -Id $proc.Id -ErrorAction SilentlyContinue
        Start-Sleep -Seconds 2
    }
}

$results = @()

$results += Run-Scenario 'tray-idle' @('--sim', '--background') $null
$results += Run-Scenario 'window-idle' @('--sim', '--page', 'lights') $null

$events = @('working', 'waiting', 'idle')
$results += Run-Scenario 'tray-with-claude-events' @('--sim', '--background') {
    param($i)
    if ($i % 10 -eq 0) {
        Start-Process $Exe -ArgumentList @('event', $events[($i / 10) % 3]) -WindowStyle Hidden | Out-Null
    }
}

if ($UserPid -gt 0 -and (Get-Process -Id $UserPid -ErrorAction SilentlyContinue)) {
    $m = Measure-Process $UserPid $Seconds $null
    $m | Add-Member -NotePropertyName scenario -NotePropertyValue 'daily-use-real-keyboard' -PassThru | ForEach-Object { $results += $_ }
}

$results | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 $Out
"done"

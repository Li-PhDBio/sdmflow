param(
    [Parameter(Mandatory)][string]$Application,
    [Parameter(Mandatory)][string]$ExpectedHash,
    [Parameter(Mandatory)][string]$Output
)
$ErrorActionPreference = 'Stop'
$Application = (Resolve-Path -LiteralPath $Application).Path
if ((Get-FileHash -LiteralPath $Application).Hash -ne $ExpectedHash) { throw 'Unexpected binary' }
$Output = [IO.Path]::GetFullPath($Output)
if (Test-Path -LiteralPath $Output) { throw 'Use a new output directory' }
[IO.Directory]::CreateDirectory($Output) | Out-Null
$oldTemp=$env:TEMP
$oldTmp=$env:TMP
try {
    $env:TEMP=$Output
    $env:TMP=$Output
    if (-not ('SdmflowWindowProbe' -as [type])) {
        Add-Type -Path (Join-Path $PSScriptRoot 'window_probe.cs')
    }
    $start=New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName=$Application
    $start.UseShellExecute=$false
    $start.CreateNoWindow=$true
    $start.WindowStyle=[Diagnostics.ProcessWindowStyle]::Hidden
    $start.WorkingDirectory=$Output
    $start.EnvironmentVariables.Clear()
    foreach ($key in @('SystemRoot','WINDIR','COMSPEC','PROCESSOR_ARCHITECTURE','NUMBER_OF_PROCESSORS','OS')) {
        $value=[Environment]::GetEnvironmentVariable($key)
        if ($value) { $start.EnvironmentVariables[$key]=$value }
    }
    foreach ($key in @('TEMP','TMP','LOCALAPPDATA','APPDATA','USERPROFILE','HOME')) {
        $start.EnvironmentVariables[$key]=$Output
    }
    $start.EnvironmentVariables['PATH']=''
    $child=[Diagnostics.Process]::Start($start)
    try {
        [SdmflowWindowProbe]::Run($child)
    } finally {
        $child.Dispose()
    }
    'PASS five workspace pages, 144 original controls, scrolling, worker limit, score options, training profiles, calibration, sampling, reset, 41 ODMAP fields and clean exit'
} finally {
    $env:TEMP=$oldTemp
    $env:TMP=$oldTmp
}

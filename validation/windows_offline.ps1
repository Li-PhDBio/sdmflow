param(
  [Parameter(Mandatory)][string]$Application,
  [Parameter(Mandatory)][string]$Data,
  [Parameter(Mandatory)][string]$Output,
  [ValidateRange(1,8)][int]$Workers=1
)
$ErrorActionPreference = 'Stop'
$Application = (Resolve-Path -LiteralPath $Application).Path
$Data = (Resolve-Path -LiteralPath $Data).Path
$Output = [IO.Path]::GetFullPath($Output)
if (Test-Path -LiteralPath $Output) { throw 'Use a new verification directory' }
if (!(Test-Path -LiteralPath (Split-Path -LiteralPath $Output))) { throw 'Output parent is missing' }
[IO.Directory]::CreateDirectory($Output) | Out-Null
$names = @('bio3','bio4','bio7','bio11','bio12')
$current = @($names | ForEach-Object { Join-Path $Data "current\$_.tif" })
$future = @($names | ForEach-Object { Join-Path $Data "future\$_.tif" })
$obs = Join-Path $Data 'observations.csv'
$models = 'GLM SRE CTA RF RFd GBM XGBOOST GAM MARS FDA ANN DNN MAXNET MAXENT'.Split(' ')
$files = @($obs) + $current + $future
$before = @($files | ForEach-Object { (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash })
function Invoke-SdmflowCheck([string[]]$Arguments) {
  $start = New-Object System.Diagnostics.ProcessStartInfo
  $start.FileName = $Application
  $start.UseShellExecute = $false
  $start.CreateNoWindow = $true
  $start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
  $start.WorkingDirectory = $Output
  $start.Arguments = ($Arguments | ForEach-Object { '"' + $_ + '"' }) -join ' '
  $start.EnvironmentVariables.Clear()
  foreach ($name in @('SystemRoot','WINDIR','COMSPEC','PROCESSOR_ARCHITECTURE','NUMBER_OF_PROCESSORS','OS')) {
    $value = [Environment]::GetEnvironmentVariable($name)
    if ($value) { $start.EnvironmentVariables[$name] = $value }
  }
  $start.EnvironmentVariables['PATH'] = ''
  foreach ($name in @('TEMP','TMP','USERPROFILE','APPDATA','LOCALAPPDATA','HOME')) {
    $start.EnvironmentVariables[$name] = $Output
  }
  $process = [Diagnostics.Process]::Start($start)
  try {
    if (!$process.WaitForExit(1200000)) { throw "Timeout $($Arguments[0])" }
    if ($process.ExitCode -ne 0) { throw "Failure $($Arguments[0]) code $($process.ExitCode)" }
  } finally { $process.Dispose() }
}
function Read-SdmflowJson([string]$File) {
  [IO.File]::ReadAllText($File, [Text.Encoding]::UTF8) | ConvertFrom-Json
}
function Assert-SdmflowOutputs([string]$Root, [string]$AuditFile) {
  $audit = Read-SdmflowJson (Join-Path $Root $AuditFile)
  $manifest = Join-Path $Root 'artifacts.json'
  if ($audit.artifacts_sha256 -ne (Get-FileHash -LiteralPath $manifest).Hash) { throw 'Manifest checksum' }
  $items = Read-SdmflowJson $manifest
  $count = 0
  foreach ($entry in $items.PSObject.Properties) {
    $path = [IO.Path]::GetFullPath((Join-Path $Root $entry.Name))
    if (!$path.StartsWith($Root + '\',[StringComparison]::OrdinalIgnoreCase)) { throw 'Invalid result path' }
    if ((Get-FileHash -LiteralPath $path).Hash -ne $entry.Value) { throw "Modified result $path" }
    $count++
  }
  if (!$count) { throw 'Empty manifest' }
  "Verified $count files in $Root"
}
$cfg = [ordered]@{
  observations=$obs; response='binary'; cv='user'; weights='uniform'; models=$models
  layers=$current; scenarios=@{future=$future}; ridge=0; importance_reps=1; workers=$Workers
}
$settings = Join-Path $Output 'project.json'
$utf8 = New-Object Text.UTF8Encoding($false)
[IO.File]::WriteAllText($settings, ($cfg | ConvertTo-Json -Depth 5), $utf8)
$fit = Join-Path $Output 'model'
$replay = Join-Path $Output 'forecast'
$recombined = Join-Path $Output 'recombined'
Invoke-SdmflowCheck -Arguments @('--project',$settings,$fit)
Assert-SdmflowOutputs $fit 'audit.json'
$execution = (Read-SdmflowJson (Join-Path $fit 'audit.json')).execution
if ($execution.workers_requested -ne $Workers -or $execution.worker_limit -gt $Workers -or $execution.peak_active -lt 1 -or $execution.peak_active -gt $execution.worker_limit -or $execution.jobs -ne 84 -or $execution.serial_maxent_jobs -ne 6) { throw 'Worker limit or MAXENT scheduling mismatch' }
$permutation = Import-Csv -LiteralPath (Join-Path $fit 'permutation.csv') -Encoding UTF8
if ($permutation.Count -ne 420) {throw 'Incomplete permutation results'}
foreach ($layer in @('statistics.html', 'metric_guide.csv', 'evaluation_summary.csv', 'importance_summary.csv')) {
  if ((Get-Item -LiteralPath (Join-Path $fit $layer)).Length -eq 0){ throw "Empty summary $layer" }
}
"Workers requested $Workers, peak $($execution.peak_active), 420 permutation scores"
$catalog = Read-SdmflowJson "$fit\catalog.json"
if ($catalog.members.Count -ne 84) { throw 'Expected 14 models with 5 folds and 1 full fit each' }
$metrics = Read-SdmflowJson "$fit\metrics.json"
foreach ($name in $models) {
  $stats = $metrics.$name
  if ($stats.folds.Count -ne 5 -or $stats.out_of_fold.raw.AUCroc -le 0.5) { throw "Missing or invalid $name" }
}
$rows = Import-Csv -LiteralPath "$fit\samples.csv" -Encoding UTF8
if ($rows.Count -ne 2488) { throw 'Unexpected sample count' }
[Array]::Reverse($current)
Invoke-SdmflowCheck -Arguments (@('--forecast',$fit,$replay) + $current)
Assert-SdmflowOutputs $replay 'forecast.json'
foreach ($layer in ($models + @('probability','binary','filtered','weighted','clamping'))) {
  if ((Get-FileHash -LiteralPath "$fit\current\$layer.tif").Hash -ne (Get-FileHash -LiteralPath "$replay\current\$layer.tif").Hash) {
    throw "Replay mismatch $layer"
  }
}
$cfg['member_source'] = 'folds'
$cfg['em_by'] = 'all'
$cfg['selection_dataset'] = 'validation'
$cfg['selection_metric'] = 'AUCroc'
$cfg['chosen_members'] = @('PA1_RUN1_GLM','PA1_RUN2_GLM','PA1_RUN1_SRE')
$assembly = Join-Path $Output 'selection.json'
[IO.File]::WriteAllText($assembly, ($cfg | ConvertTo-Json -Depth 5), $utf8)
Invoke-SdmflowCheck -Arguments (@('--assemble',$fit,$assembly,$recombined) + $future)
Assert-SdmflowOutputs $recombined 'assembly.json'
$group = Read-SdmflowJson "$recombined\ensembles\all\members.json"
if (!$group.active -or $group.members.Count -ne 3) { throw 'Missing selected models' }
for ($i=0; $i -lt $files.Count; $i++) {
  if ((Get-FileHash -LiteralPath $files[$i]).Hash -ne $before[$i]) { throw 'Input changed' }
}
"PASS 14 algorithms, 84 fits, 2488 records, 19 replayed grids, 3 recombined fits and 11 source hashes"

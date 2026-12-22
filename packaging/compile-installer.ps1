param(
    [Parameter(Mandatory)][string]$Package,
    [Parameter(Mandatory)][string]$Compiler,
    [Parameter(Mandatory)][string]$Output
)
$ErrorActionPreference = 'Stop'
$Package = (Resolve-Path -LiteralPath $Package).Path
$Output = [System.IO.Path]::GetFullPath($Output)
$target = [System.IO.Path]::GetDirectoryName($Output)
$env:TEMP = $target
$env:TMP = $target
if (!(Test-Path -LiteralPath "$Package\Sdmflow.exe" -PathType Leaf) -or (Test-Path -LiteralPath "$Package\Uninstall.exe")) { throw 'Invalid package directory' }
$entries = Get-ChildItem -LiteralPath $Package -Recurse -Force
$commands = foreach ($entry in $entries | Sort-Object { $_.FullName.Length } -Descending) {
    $file = $entry.FullName.Substring($Package.Length + 1)
    if ($file -match '[\x00-\x1f"*?]' -or $entry.Attributes.HasFlag([System.IO.FileAttributes]::ReparsePoint)) { throw "Invalid path $file" }
    $file = $file.Replace('$', '$$')
    if ($entry.PSIsContainer) { 'RMDir "$INSTDIR\' + $file + '"' }
    else { 'Delete "$INSTDIR\' + $file + '"' }
}
$manifest = Join-Path $target 'uninstall-list.nsh'
$commands | Set-Content -LiteralPath $manifest -Encoding utf8BOM
& $Compiler /V2 /INPUTCHARSET UTF8 "/DPACKAGE=$Package" "/DTARGET=$Output" "/DUNINSTALL_LIST=$manifest" "$PSScriptRoot\windows.nsi"
if ($LASTEXITCODE -ne 0) { throw "Installer compilation failed ($LASTEXITCODE)" }
Get-FileHash -LiteralPath $Output -Algorithm SHA256

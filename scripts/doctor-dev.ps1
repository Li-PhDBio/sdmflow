$ErrorActionPreference = "Stop"

$projectRoot = Split-Path -Parent $PSScriptRoot
$env:CARGO_HOME = "E:\toolchains\rust\cargo"
$env:RUSTUP_HOME = "E:\toolchains\rust\rustup"

$requiredTools = @(
    @{ Name = "VS Code"; Command = "code"; Arguments = @("--version") },
    @{ Name = "Rust compiler"; Command = "E:\toolchains\rust\cargo\bin\rustc.exe"; Arguments = @("--version") },
    @{ Name = "Cargo"; Command = "E:\toolchains\rust\cargo\bin\cargo.exe"; Arguments = @("--version") },
    @{ Name = "Python"; Command = Join-Path $projectRoot ".venv\Scripts\python.exe"; Arguments = @("--version") },
    @{ Name = "Java"; Command = "java"; Arguments = @("-version") }
)

$optionalTools = @(
    @{ Name = "NVIDIA GPU"; Command = "nvidia-smi"; Arguments = @("--query-gpu=name,memory.total,driver_version,compute_cap", "--format=csv,noheader") }
)

function Test-DevelopmentTool {
    param(
        [hashtable] $Tool,
        [bool] $Required
    )

    Write-Host "`n[$($Tool.Name)]"
    try {
        $output = & $Tool.Command @($Tool.Arguments) 2>&1
        $exitCode = $LASTEXITCODE
        $output | ForEach-Object {
            Write-Host $_
        }
        if ($exitCode -ne 0) {
            throw "Command exited with code $exitCode."
        }
    }
    catch {
        if ($Required) {
            Write-Host "NOT READY: $($_.Exception.Message)" -ForegroundColor Red
            return $false
        }

        Write-Host "NOT DETECTED: $($_.Exception.Message)" -ForegroundColor Yellow
    }

    return $true
}

$requiredReady = @($requiredTools | ForEach-Object {
    Test-DevelopmentTool -Tool $_ -Required $true
})

$optionalTools | ForEach-Object {
    Test-DevelopmentTool -Tool $_ -Required $false | Out-Null
}

if ($requiredReady -contains $false) {
    throw "Development environment is incomplete."
}

Write-Host "`nDevelopment environment is ready." -ForegroundColor Green

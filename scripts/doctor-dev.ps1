$ErrorActionPreference = "Stop"

$tools = @(
    @{ Name = "VS Code"; Command = "code"; Arguments = @("--version") },
    @{ Name = "Rust compiler"; Command = "E:\toolchains\rust\cargo\bin\rustc.exe"; Arguments = @("--version") },
    @{ Name = "Cargo"; Command = "E:\toolchains\rust\cargo\bin\cargo.exe"; Arguments = @("--version") },
    @{ Name = "Python"; Command = ".\.venv\Scripts\python.exe"; Arguments = @("--version") },
    @{ Name = "Java"; Command = "java"; Arguments = @("-version") },
    @{ Name = "NVIDIA GPU"; Command = "nvidia-smi"; Arguments = @("--query-gpu=name,memory.total,driver_version,compute_cap", "--format=csv,noheader") }
)

$failed = $false
foreach ($tool in $tools) {
    Write-Host "`n[$($tool.Name)]"
    try {
        & $tool.Command @($tool.Arguments)
    }
    catch {
        $failed = $true
        Write-Host "NOT READY: $($_.Exception.Message)" -ForegroundColor Red
    }
}

if ($failed) {
    throw "Development environment is incomplete."
}

Write-Host "`nDevelopment environment is ready." -ForegroundColor Green


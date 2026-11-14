# Open the RustForge PC app.
# Starts the model tunnel when port 11434 is quiet, then serves the app at http://127.0.0.1:8787/

$Key = Join-Path $env:USERPROFILE "oracle_indus"
$Target = "ubuntu@89.168.127.135"
$Listening = Get-NetTCPConnection -LocalPort 11434 -State Listen -ErrorAction SilentlyContinue

if (-not $Listening) {
    if (-not (Test-Path $Key)) {
        Write-Error "SSH key not found at $Key"
        exit 1
    }
    Start-Process ssh -ArgumentList @(
        "-i", $Key,
        "-o", "BatchMode=yes",
        "-N",
        "-L", "11434:127.0.0.1:11434",
        $Target
    )
    Start-Sleep -Seconds 2
}

$App = Get-NetTCPConnection -LocalPort 8787 -State Listen -ErrorAction SilentlyContinue
if (-not $App) {
    $Binary = Join-Path $PSScriptRoot "..\target\debug\rustforge-app.exe"
    if (-not (Test-Path $Binary)) {
        $Binary = "cargo"
        Start-Process powershell -ArgumentList @(
            "-NoExit", "-Command",
            "Set-Location '$PSScriptRoot\..'; cargo run -p rustforge-app"
        )
    } else {
        Start-Process $Binary -WorkingDirectory (Join-Path $PSScriptRoot "..")
    }
    Start-Sleep -Seconds 2
}

Start-Process "http://127.0.0.1:8787/"

# Open the RustForge chat in the browser.
# Starts an SSH tunnel to the VPS when port 11434 is not already listening.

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

Start-Process "http://127.0.0.1:11434/"

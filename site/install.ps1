# Rancor: https://github.com/Bloom-Corp/rancor
#
#   irm https://bloom-corp.github.io/rancor/install.ps1 | iex
#
# Fetches the latest release from GitHub, compares it with the SHA-256 GitHub gives for it, and installs it for you only.
# No administrator, no account. Remove it under Settings > Apps > Installed apps.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'   # Windows PowerShell downloads many times faster without its own bar.
    $say = { param($t, $c = 'Gray') Write-Host "  $t" -ForegroundColor $c }

    Write-Host ''
    Write-Host '   / / /  ' -ForegroundColor DarkYellow -NoNewline
    Write-Host 'RANCOR' -ForegroundColor White
    Write-Host ''

    if ([Environment]::OSVersion.Version.Build -lt 22000) { & $say 'Windows 11 is required.' Red; return }

    $dir = Join-Path ([IO.Path]::GetTempPath()) ('rancor-' + [Guid]::NewGuid().ToString('n'))
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
        $release = Invoke-RestMethod 'https://api.github.com/repos/Bloom-Corp/rancor/releases/latest' -Headers @{ Accept = 'application/vnd.github+json' }
        # What the computer has inside, not what this PowerShell was built for.
        $arm = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment').PROCESSOR_ARCHITECTURE -eq 'ARM64'
        $asset = $null
        if ($arm) { $asset = $release.assets | Where-Object name -eq 'rancor-setup-arm64.exe' | Select-Object -First 1 }
        if (-not $asset) { $asset = $release.assets | Where-Object name -eq 'rancor-setup.exe' | Select-Object -First 1 }
        if (-not $asset -or $asset.digest -notmatch '^sha256:[0-9a-f]{64}$') { throw 'Latest release is missing a setup file with a checksum.' }

        & $say ('Downloading {0} ({1:n1} MB)...' -f $release.tag_name, ($asset.size / 1MB))
        $null = New-Item -ItemType Directory $dir
        $file = Join-Path $dir 'rancor-setup.exe'
        Invoke-WebRequest $asset.browser_download_url -OutFile $file -UseBasicParsing

        $sum = 'sha256:' + (Get-FileHash $file -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($sum -ne $asset.digest) { throw 'Checksum mismatch - nothing was installed.' }
        & $say 'SHA-256 verified.'

        $setup = Start-Process $file '--install' -PassThru
        $null = $setup.Handle   # Without this the exit code is lost.
        if (-not $setup.WaitForExit(60000)) { throw 'Installer timed out.' }
        if ($setup.ExitCode) { throw "Installer exited with code $($setup.ExitCode)." }
        & $say 'Installed. Look at your taskbar.' DarkYellow
    } catch {
        & $say "Install failed: $($_.Exception.Message)" Red
        & $say 'Download the installer manually at: https://github.com/Bloom-Corp/rancor/releases/latest'
    } finally {
        if (Test-Path $dir) { Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue }
    }
    Write-Host ''
}

# Run in Windows PowerShell 5.1 or PowerShell 7 as your normal user.
& {
    $ErrorActionPreference = 'Stop'
    if ($env:OS -ne 'Windows_NT' -or -not [Environment]::Is64BitOperatingSystem) {
        throw 'agtalk requires 64-bit Windows 10 or newer.'
    }
    $dir = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString('N'))
    $null = New-Item -Type Directory -Path $dir
    $exe = Join-Path $dir 'agtalk.exe'
    try {
        $url = 'https://github.com/ttizze/agtalk/releases/download/v0.1.3/agtalk-windows-x64.exe'
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $exe
        if ((Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash -ne 'b3462ec25a6cae5b911befca0fc38eec18babb47d5205fbec4514a913bc8b609') {
            throw 'agtalk download checksum mismatch.'
        }
        & $exe install
        if ($LASTEXITCODE -ne 0) { throw 'agtalk installation failed.' }
        & "$HOME\.local\bin\agtalk.exe" status
        if ($LASTEXITCODE -ne 0) { throw 'agtalk receiver is not running.' }
    } finally {
        if (Test-Path -LiteralPath $exe) { Remove-Item -LiteralPath $exe -Force }
        Remove-Item -LiteralPath $dir
    }
}

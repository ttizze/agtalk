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
        $url = 'https://github.com/ttizze/agtalk/releases/download/v0.1.0/agtalk-windows-x64.exe'
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $exe
        if ((Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash -ne '2a80faea9337969a99ee867a1c08c62aeb142b4f81dc8fa0fe9744995866ff3f') {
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

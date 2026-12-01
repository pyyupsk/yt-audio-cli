# Installs yt-audio-cli from GitHub Releases on Windows.
#
#   irm https://raw.githubusercontent.com/pyyupsk/yt-audio-cli/main/install.ps1 | iex
#
# YT_AUDIO_CLI_VERSION         version to install, such as 1.0.1 (default: latest)
# YT_AUDIO_CLI_INSTALL_DIR     folder for the binary (default: %LOCALAPPDATA%\Programs\yt-audio-cli)
# YT_AUDIO_CLI_NO_MODIFY_PATH  set to 1 to leave the user PATH alone

# A script block keeps these variables out of the session that runs `iex`.
& {
  $ErrorActionPreference = 'Stop'
  # Windows PowerShell 5.1 draws a slow progress bar and may default to old TLS.
  $ProgressPreference = 'SilentlyContinue'
  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

  $repo = 'pyyupsk/yt-audio-cli'
  $archive = 'yt-audio-cli-x86_64-pc-windows-msvc.zip'
  $dir = $env:YT_AUDIO_CLI_INSTALL_DIR
  if (-not $dir) {
    $dir = Join-Path $env:LOCALAPPDATA 'Programs\yt-audio-cli'
  }

  if ($env:YT_AUDIO_CLI_VERSION) {
    $base = "https://github.com/$repo/releases/download/v$($env:YT_AUDIO_CLI_VERSION.TrimStart('v'))"
  } else {
    $base = "https://github.com/$repo/releases/latest/download"
  }

  # Download and check it.

  $tmp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
  New-Item -ItemType Directory -Path $tmp | Out-Null
  try {
    Write-Host "Downloading $archive"
    Invoke-WebRequest "$base/$archive" -OutFile "$tmp\$archive" -UseBasicParsing
    Invoke-WebRequest "$base/SHA256SUMS" -OutFile "$tmp\SHA256SUMS" -UseBasicParsing

    $line = Get-Content "$tmp\SHA256SUMS" | Where-Object { $_.EndsWith(" $archive") }
    $expected = "$line".Split(' ')[0]
    $actual = (Get-FileHash "$tmp\$archive" -Algorithm SHA256).Hash.ToLower()
    if (-not $expected -or $actual -ne $expected) {
      throw "checksum of $archive does not match SHA256SUMS"
    }

    # Install it.

    Expand-Archive "$tmp\$archive" -DestinationPath "$tmp\out" -Force
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    Copy-Item "$tmp\out\yt-audio-cli.exe" $dir -Force
  } finally {
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
  }

  $exe = Join-Path $dir 'yt-audio-cli.exe'
  Write-Host "Installed $(& $exe --version) to $dir"

  # Put the folder on the user PATH for new terminals.

  $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
  $parts = "$userPath".Split(';') | Where-Object { $_ }
  if ($parts -contains $dir) {
    return
  }

  if ($env:YT_AUDIO_CLI_NO_MODIFY_PATH -eq '1') {
    Write-Host "Add $dir to PATH to run yt-audio-cli"
    return
  }

  [Environment]::SetEnvironmentVariable('Path', (@($parts) + $dir) -join ';', 'User')
  $env:Path = "$env:Path;$dir"
  Write-Host "Added $dir to your PATH"
  Write-Host 'Open a new terminal, then run: yt-audio-cli URL'
}

# Optional, current-user registration only. Run after choosing the final app folder.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)]
    [ValidateSet('Edge','Chrome','Chromium')]
    [string]$Browser,
    [switch]$Remove
)
$ErrorActionPreference = 'Stop'
$vendor = @{ Edge = 'Microsoft\Edge'; Chrome = 'Google\Chrome'; Chromium = 'Chromium' }[$Browser]
$path = "HKCU:\Software\$vendor\NativeMessagingHosts\io.qyroq.tab"
$folder = Join-Path $env:LOCALAPPDATA 'Qyroq\NativeMessaging'
$file = Join-Path $folder "io.qyroq.tab.$Browser.json"
if ($Remove) {
    if ((Test-Path -LiteralPath $path) -and ((Get-Item -LiteralPath $path).GetValue('') -eq $file)) {
        Remove-Item -LiteralPath $path
    }
    if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
    return
}
$exe = (Get-Item -LiteralPath (Join-Path $PSScriptRoot 'qyroq.exe')).FullName
$manifest = @{
    name = 'io.qyroq.tab'
    description = 'Qyroq Tab'
    path = $exe
    type = 'stdio'
    allowed_origins = @('chrome-extension://fbeidmbnnfknjoaancdhcghnnkmolakl/')
}
[IO.Directory]::CreateDirectory($folder) | Out-Null
[IO.File]::WriteAllText($file, ($manifest | ConvertTo-Json), [Text.UTF8Encoding]::new($false))
New-Item -Path $path -Force | Out-Null
Set-Item -LiteralPath $path -Value $file
Write-Output "Qyroq Tab registered for $Browser"

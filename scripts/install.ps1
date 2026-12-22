# Rustpad++'ı kullanıcı klasörüne kopyalar ve dosyaların sağ tık menüsüne ekler. Yönetici izni gerekmez.
#   .\scripts\install.ps1               kurar veya günceller
#   .\scripts\install.ps1 -Language tr  menü yazısının dilini seçer (tr, en); verilmezse Windows'un dili
#   .\scripts\install.ps1 -Uninstall    menüyü ve kopyayı kaldırır; ayarlara dokunmaz
param(
    [string]$Source,
    [string]$Target = (Join-Path $env:USERPROFILE 'Apps\Rustpad++'),
    [ValidateSet('tr', 'en')][string]$Language,
    [switch]$Uninstall
)
$ErrorActionPreference = 'Stop'
$exe = Join-Path $Target 'rustpad.exe'
# PowerShell'in kayıt sürücüsü '*' adını joker sayar; bu yüzden .NET kullanılır.
$key = 'Software\Classes\*\shell\RustpadPlusPlus'
$user = [Microsoft.Win32.Registry]::CurrentUser

if ($Uninstall) {
    $user.DeleteSubKeyTree($key, $false)
    if (Test-Path -LiteralPath $exe) { Remove-Item -LiteralPath $exe }
    Write-Output 'Kaldırıldı.'
    return
}

if (-not $Source) {
    $root = Split-Path $PSScriptRoot
    $Source = 'target\release', 'target-release\release' |
        ForEach-Object { Join-Path $root "$_\rustpad.exe" } |
        Where-Object { Test-Path -LiteralPath $_ } |
        Sort-Object { (Get-Item -LiteralPath $_).LastWriteTime } -Descending |
        Select-Object -First 1
    if (-not $Source) { throw 'rustpad.exe bulunamadı. Önce: cargo build --release -p rp-app' }
}
New-Item -ItemType Directory -Force -Path $Target | Out-Null
try { Copy-Item -LiteralPath $Source -Destination $exe -Force }
catch [System.IO.IOException] { throw "Kopyalanamadı; Rustpad++ açıksa kapatıp yeniden deneyin. $_" }

$lang = if ($Language) { $Language } else { [Globalization.CultureInfo]::CurrentUICulture.TwoLetterISOLanguageName }
$label = if ($lang -eq 'tr') { 'Rustpad++ ile aç' } else { 'Open with Rustpad++' }
$menu = $user.CreateSubKey($key)
$menu.SetValue('', $label)
$menu.SetValue('Icon', "`"$exe`",0")
$command = $menu.CreateSubKey('command')
$command.SetValue('', "`"$exe`" `"%1`"")
$command.Close()
$menu.Close()
Write-Output "Kuruldu: $exe"

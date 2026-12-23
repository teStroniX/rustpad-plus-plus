# Rustpad++'ı kullanıcı klasörüne kopyalar, Başlat menüsüne ve dosyaların sağ tık menüsüne ekler. Yönetici izni gerekmez.
#   .\scripts\install.ps1               kurar veya günceller
#   .\scripts\install.ps1 -Language tr  menü yazısının ve mesajların dilini seçer (tr, en); verilmezse Windows'un dili
#   .\scripts\install.ps1 -Uninstall    menüleri ve kopyayı kaldırır; ayarlara dokunmaz
param(
    [string]$Source,
    [string]$Target = (Join-Path $env:USERPROFILE 'Apps\Rustpad++'),
    [ValidateSet('tr', 'en')][string]$Language,
    [switch]$Uninstall
)
$ErrorActionPreference = 'Stop'
$lang = if ($Language) { $Language } else { [Globalization.CultureInfo]::CurrentUICulture.TwoLetterISOLanguageName }
$text = if ($lang -eq 'tr') {
    @{
        Menu     = 'Rustpad++ ile aç'
        Done     = 'Kuruldu:'
        Removed  = 'Kaldırıldı.'
        NotFound = 'rustpad.exe bulunamadı. Önce: cargo build --release -p rp-app'
        Locked   = 'Kopyalanamadı; Rustpad++ açıksa kapatıp yeniden deneyin.'
    }
} else {
    @{
        Menu     = 'Open with Rustpad++'
        Done     = 'Installed:'
        Removed  = 'Removed.'
        NotFound = 'rustpad.exe not found. First run: cargo build --release -p rp-app'
        Locked   = 'Could not copy; if Rustpad++ is running, close it and try again.'
    }
}
$exe = Join-Path $Target 'rustpad.exe'
# PowerShell'in kayıt sürücüsü '*' adını joker sayar; bu yüzden .NET kullanılır.
$key = 'Software\Classes\*\shell\RustpadPlusPlus'
$user = [Microsoft.Win32.Registry]::CurrentUser
# Kısayol olmadan Windows araması uygulamayı dosya adıyla (rustpad.exe) gösterir.
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Rustpad++.lnk'

if ($Uninstall) {
    $user.DeleteSubKeyTree($key, $false)
    if (Test-Path -LiteralPath $shortcut) { Remove-Item -LiteralPath $shortcut }
    if (Test-Path -LiteralPath $exe) { Remove-Item -LiteralPath $exe }
    Write-Output $text.Removed
    return
}

# İndirilen arşivde program betiğin yanındadır.
$beside = Join-Path $PSScriptRoot 'rustpad.exe'
if (-not $Source -and (Test-Path -LiteralPath $beside)) { $Source = $beside }
if (-not $Source) {
    $root = Split-Path $PSScriptRoot
    $Source = 'target\release', 'target-release\release' |
        ForEach-Object { Join-Path $root "$_\rustpad.exe" } |
        Where-Object { Test-Path -LiteralPath $_ } |
        Sort-Object { (Get-Item -LiteralPath $_).LastWriteTime } -Descending |
        Select-Object -First 1
    if (-not $Source) { throw $text.NotFound }
}
New-Item -ItemType Directory -Force -Path $Target | Out-Null
try { Copy-Item -LiteralPath $Source -Destination $exe -Force }
catch [System.IO.IOException] { throw "$($text.Locked) $_" }

$menu = $user.CreateSubKey($key)
$menu.SetValue('', $text.Menu)
$menu.SetValue('Icon', "`"$exe`",0")
$command = $menu.CreateSubKey('command')
$command.SetValue('', "`"$exe`" `"%1`"")
$command.Close()
$menu.Close()

$link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
$link.TargetPath = $exe
$link.WorkingDirectory = $env:USERPROFILE
$link.IconLocation = "$exe,0"
$link.Save()
Write-Output "$($text.Done) $exe"

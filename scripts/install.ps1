# Rustpad++'ı kullanıcı klasörüne kopyalar, Başlat menüsüne ve dosyaların sağ tık menüsüne ekler. Yönetici izni gerekmez.
#   .\scripts\install.ps1               kurar veya günceller
#   .\scripts\install.ps1 -Language tr  menü yazısının ve mesajların dilini seçer (tr, en); verilmezse Windows'un dili
#   .\scripts\install.ps1 -Default      sormadan metin ve kod dosyalarının varsayılan uygulaması yapar (-NoDefault: yapmaz, sormaz)
#   .\scripts\install.ps1 -Uninstall    menüleri, dosya türlerini ve kopyayı kaldırır; ayarlara dokunmaz
param(
    [string]$Source,
    [string]$Target = (Join-Path $env:USERPROFILE 'Apps\Rustpad++'),
    [ValidateSet('tr', 'en')][string]$Language,
    [switch]$Default,
    [switch]$NoDefault,
    [switch]$Uninstall,
    # Denemeler gerçek kayda ve Başlat menüsüne dokunmasın diye değiştirilir.
    [string]$RegistryRoot = 'Software',
    [string]$Programs = [Environment]::GetFolderPath('Programs')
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
        Type     = 'Metin dosyası'
        About    = 'Hafif metin düzenleyici'
        Ask      = 'Rustpad++ metin ve kod dosyalarının varsayılan uygulaması olsun mu? (e/h)'
        Yes      = '^(e|y)'
        Set      = 'Varsayılan uygulama yapıldı: {0} dosya türü. Tek tek değiştirmek için: Rustpad++ > Ayarlar > Dosya türleri.'
        Chosen   = "Şu türler için daha önce başka bir uygulama seçmişsiniz; Windows bunu yalnızca size değiştirtir:`n  {0}"
        Settings = 'Açılan Ayarlar sayfasında Rustpad++ için bu türleri seçin.'
    }
} else {
    @{
        Menu     = 'Open with Rustpad++'
        Done     = 'Installed:'
        Removed  = 'Removed.'
        NotFound = 'rustpad.exe not found. First run: cargo build --release -p rp-app'
        Locked   = 'Could not copy; if Rustpad++ is running, close it and try again.'
        Type     = 'Text file'
        About    = 'Lightweight text editor'
        Ask      = 'Make Rustpad++ the default app for text and code files? (y/n)'
        Yes      = '^y'
        Set      = 'Made the default app for {0} file types. To change them one by one: Rustpad++ > Settings > File types.'
        Chosen   = "You chose another app for these types earlier, and Windows lets only you change that:`n  {0}"
        Settings = 'Choose them for Rustpad++ on the Settings page that opens.'
    }
}
$exe = Join-Path $Target 'rustpad.exe'
# PowerShell'in kayıt sürücüsü '*' adını joker sayar; bu yüzden .NET kullanılır.
$classes = "$RegistryRoot\Classes"
$key = "$classes\*\shell\RustpadPlusPlus"
$user = [Microsoft.Win32.Registry]::CurrentUser
# Kısayol olmadan Windows araması uygulamayı dosya adıyla (rustpad.exe) gösterir.
$shortcut = Join-Path $Programs 'Rustpad++.lnk'

# --- Dosya türleri ---
$progId = 'RustpadPlusPlus.File'
$own = "$RegistryRoot\RustpadPlusPlus"
$registered = "$RegistryRoot\RegisteredApplications"
# Varsayılan yapılan türler; uygulamadaki liste (filetypes.rs) ile aynı.
$types = -split @'
.txt .log .md .markdown .tsv .ini .cfg .conf .config .properties .env .editorconfig .gitignore .gitattributes
.json .jsonc .json5 .http .rest .xml .xsd .xsl .yaml .yml .toml .sql .css .scss .less .js .mjs .cjs .jsx .ts .tsx .vue .svelte
.rs .go .c .h .cpp .cc .cxx .hpp .cs .csproj .vb .java .kt .kts .gradle .swift .dart .rb .php .pl .pm .lua .r .jl
.sh .bash .zsh .fish .ps1 .psm1 .psd1 .diff .patch .tex .srt .proto .graphql .tf .cmake .mk .age
'@
# Çift tıklanınca çalışan ya da başka programda açılan türler: yalnızca "Birlikte aç" listesine girer.
$offered = -split '.csv .html .htm .svg .py .pyw .bat .cmd .reg .vbs'

function Set-Value([string]$Path, [string]$Name, [string]$Value) {
    $k = $user.CreateSubKey($Path)
    $k.SetValue($Name, $Value)
    $k.Close()
}
function Get-Value([string]$Path, [string]$Name) {
    $k = $user.OpenSubKey($Path)
    if ($k) { $k.GetValue($Name); $k.Close() }
}
function Remove-Value([string]$Path, [string]$Name) {
    $k = $user.OpenSubKey($Path, $true)
    if (-not $k) { return }
    $k.DeleteValue($Name, $false)
    $empty = $k.ValueCount + $k.SubKeyCount -eq 0
    $k.Close()
    # Yalnızca boş kalan anahtar silinir.
    if ($empty) { $user.DeleteSubKey($Path, $false) }
}
# Gezgin simgeleri ve varsayılanları yeniden okur.
function Update-Explorer {
    if ($RegistryRoot -ne 'Software') { return }
    $shell = Add-Type -PassThru -Namespace RustpadPlusPlus -Name Shell -MemberDefinition @'
[DllImport("shell32.dll")] public static extern void SHChangeNotify(int e, uint f, IntPtr a, IntPtr b);
'@
    $shell::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)
}
function Register-Types {
    Set-Value "$classes\$progId" '' $text.Type
    Set-Value "$classes\$progId\DefaultIcon" '' "`"$exe`",0"
    Set-Value "$classes\$progId\shell\open\command" '' "`"$exe`" `"%1`""
    Set-Value "$own\Capabilities" 'ApplicationName' 'Rustpad++'
    Set-Value "$own\Capabilities" 'ApplicationDescription' $text.About
    foreach ($t in $types + $offered) {
        Set-Value "$own\Capabilities\FileAssociations" $t $progId
        Set-Value "$classes\$t\OpenWithProgids" $progId ''
    }
    Set-Value $registered 'Rustpad++' "$own\Capabilities"
}
function Unregister-Types {
    foreach ($t in $types + $offered) {
        if ((Get-Value "$classes\$t" '') -eq $progId) {
            # Kurulumdan önceki varsayılan geri gelir.
            $before = Get-Value "$own\Before" $t
            if ($before) { Set-Value "$classes\$t" '' $before } else { Remove-Value "$classes\$t" '' }
        }
        Remove-Value "$classes\$t\OpenWithProgids" $progId
        $k = $user.OpenSubKey("$classes\$t")
        if ($k) {
            $empty = $k.ValueCount + $k.SubKeyCount -eq 0
            $k.Close()
            if ($empty) { $user.DeleteSubKey("$classes\$t", $false) }
        }
    }
    $user.DeleteSubKeyTree("$classes\$progId", $false)
    $user.DeleteSubKeyTree($own, $false)
    $k = $user.OpenSubKey($registered, $true)
    if ($k) { $k.DeleteValue('Rustpad++', $false); $k.Close() }
}
# Windows, kullanıcının seçtiği uygulamayı (UserChoice) programların değiştirmesine izin vermez; o türler listelenir.
function Set-DefaultApp {
    $chosen = @()
    $done = 0
    foreach ($t in $types) {
        $choice = Get-Value "$RegistryRoot\Microsoft\Windows\CurrentVersion\Explorer\FileExts\$t\UserChoice" 'ProgId'
        if ($choice -and $choice -ne $progId) { $chosen += $t; continue }
        $before = Get-Value "$classes\$t" ''
        if ($before -and $before -ne $progId) { Set-Value "$own\Before" $t $before }
        Set-Value "$classes\$t" '' $progId
        $done++
    }
    Write-Output ($text.Set -f $done)
    if ($chosen) {
        Write-Output ($text.Chosen -f ($chosen -join ' '))
        if ($RegistryRoot -eq 'Software') {
            Write-Output $text.Settings
            Start-Process 'ms-settings:defaultapps?registeredAppUser=Rustpad%2B%2B'
        }
    }
}

if ($Uninstall) {
    $user.DeleteSubKeyTree($key, $false)
    Unregister-Types
    Update-Explorer
    if (Test-Path -LiteralPath $shortcut) { Remove-Item -LiteralPath $shortcut }
    if (Test-Path -LiteralPath $exe) { Remove-Item -LiteralPath $exe }
    # Uygulama içinden güncellemenin bıraktığı önceki sürüm.
    $old = Join-Path $Target 'rustpad.old.exe'
    if (Test-Path -LiteralPath $old) { Remove-Item -LiteralPath $old }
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

Register-Types
# Yanıt saklanır; güncellemede yeniden sorulmaz ve ayar kendiliğinden değiştirilmez.
$asked = Get-Value $own 'Default'
$answer = if ($Default) { 'yes' } elseif ($NoDefault) { 'no' }
if (-not $answer -and -not $asked -and [Environment]::UserInteractive -and -not [Console]::IsInputRedirected) {
    # Etkileşimsiz kabukta soru hata verir; o zaman kurulum sormadan tamamlanır.
    try { $answer = if ((Read-Host $text.Ask) -match $text.Yes) { 'yes' } else { 'no' } } catch { $answer = $null }
}
if ($answer) { Set-Value $own 'Default' $answer }
if ($answer -eq 'yes') { Set-DefaultApp }
Update-Explorer

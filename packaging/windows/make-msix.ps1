# Microsoft Store に出す MSIX パッケージを作る（Windows で動かす。Windows SDK の makeappx・makepri が要る）。
#
#   pwsh packaging/windows/make-msix.ps1 -Exe target/release/nucleus.exe -Tag v1.4.0 -Out nucleus-windows-x86_64.msix
#
# -IdentityName・-Publisher・-PublisherDisplayName・-DisplayName は Partner Center の「製品の ID」にある値。
# 省略すると試し用の値になる（Store には出せない。-TestSign で自分の PC に入れて試せる）。
# Store に出すパッケージは署名しない（Store が署名する）。
param(
    [Parameter(Mandatory)] [string] $Exe,
    [Parameter(Mandatory)] [string] $Tag,
    [Parameter(Mandatory)] [string] $Out,
    [string] $Web = '',
    [string] $IdentityName = '',
    [string] $Publisher = '',
    [string] $PublisherDisplayName = '',
    # Partner Center で予約した製品名（AppxManifest の DisplayName は、これと同じでなければならない）。
    [string] $DisplayName = '',
    # 自分で作った証明書で署名して、この PC に入れて試せるようにする（管理者の PowerShell で動かす）。
    [switch] $TestSign
)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$root = Resolve-Path (Join-Path $here '..\..')

if (-not $IdentityName) { $IdentityName = 'Nucleus.Test' }
if (-not $Publisher) { $Publisher = 'CN=Nucleus Test' }
if (-not $PublisherDisplayName) { $PublisherDisplayName = 'Nucleus' }
if (-not $DisplayName) { $DisplayName = 'Nucleus' }

# MSIX の版は 4 つの数（Store では最後が 0）。v1.4.0-beta.2 → 1.4.0.0
if ($Tag -notmatch '^v?(\d+)\.(\d+)\.(\d+)') { throw "版を読めない: $Tag" }
$version = "$($Matches[1]).$($Matches[2]).$($Matches[3]).0"

function Find-SdkTool([string] $name) {
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $tool = Get-ChildItem -Path $kits -Recurse -Filter $name -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match '\\x64\\' } |
        Sort-Object FullName | Select-Object -Last 1
    if (-not $tool) { throw "$name が見つからない（Windows SDK を入れる）" }
    $tool.FullName
}
$makeappx = Find-SdkTool 'makeappx.exe'
$makepri = Find-SdkTool 'makepri.exe'

# パッケージの中身を並べる。
$stage = Join-Path ([IO.Path]::GetTempPath()) "nucleus-msix-$PID"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Path $stage | Out-Null
Copy-Item $Exe (Join-Path $stage 'nucleus.exe')
Copy-Item (Join-Path $root 'README.md') $stage
Copy-Item -Recurse (Join-Path $here 'Assets') (Join-Path $stage 'Assets')
if ($Web) { Copy-Item -Recurse $Web (Join-Path $stage 'web') }

$manifest = Get-Content -Raw -Encoding UTF8 (Join-Path $here 'AppxManifest.xml')
$manifest = $manifest.Replace('{IDENTITY_NAME}', [Security.SecurityElement]::Escape($IdentityName))
$manifest = $manifest.Replace('{PUBLISHER}', [Security.SecurityElement]::Escape($Publisher))
$manifest = $manifest.Replace('{PUBLISHER_DISPLAY_NAME}', [Security.SecurityElement]::Escape($PublisherDisplayName))
$manifest = $manifest.Replace('{DISPLAY_NAME}', [Security.SecurityElement]::Escape($DisplayName))
$manifest = $manifest.Replace('{VERSION}', $version)
[IO.File]::WriteAllText((Join-Path $stage 'AppxManifest.xml'), $manifest, (New-Object Text.UTF8Encoding $false))

# 大きさ違いのロゴ（.scale-200 など）を選べるように、resources.pri を作る。
$priconfig = Join-Path ([IO.Path]::GetTempPath()) "nucleus-priconfig-$PID.xml"
& $makepri createconfig /cf $priconfig /dq en-US /pv 10.0.0 /o
if ($LASTEXITCODE) { throw 'makepri createconfig に失敗した' }
# 大きさごとに resources.scale-200.pri などへ分けない（分けるのは bundle のとき。1 つの MSIX では 1 つにまとめる）。
[xml] $cfg = Get-Content -Raw $priconfig
$cfg.resources.SelectNodes('packaging') | ForEach-Object { $cfg.resources.RemoveChild($_) | Out-Null }
$cfg.Save($priconfig)
& $makepri new /pr $stage /cf $priconfig /of (Join-Path $stage 'resources.pri') /o
if ($LASTEXITCODE) { throw 'makepri new に失敗した' }

& $makeappx pack /d $stage /p $Out /o
if ($LASTEXITCODE) { throw 'makeappx pack に失敗した' }

if ($TestSign) {
    $signtool = Find-SdkTool 'signtool.exe'
    $cert = Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Subject -eq $Publisher } | Select-Object -First 1
    if (-not $cert) {
        $cert = New-SelfSignedCertificate -Type Custom -Subject $Publisher -KeyUsage DigitalSignature `
            -FriendlyName 'Nucleus MSIX test' -CertStoreLocation Cert:\CurrentUser\My `
            -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
        # この PC で信頼する（管理者の権限が要る）。
        $cer = Join-Path ([IO.Path]::GetTempPath()) 'nucleus-test.cer'
        Export-Certificate -Cert $cert -FilePath $cer | Out-Null
        Import-Certificate -FilePath $cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
    }
    & $signtool sign /fd SHA256 /sha1 $cert.Thumbprint $Out
    if ($LASTEXITCODE) { throw 'signtool sign に失敗した' }
    Write-Host "署名した。ダブルクリックか Add-AppxPackage $Out で入れられる。"
}

Remove-Item -Recurse -Force $stage, $priconfig
Write-Host "作った: $Out（版 $version、$IdentityName）"

$ErrorActionPreference = 'Stop'
$data = Get-Content (Resolve-Path "$PSScriptRoot\..\engine\chromium.json") -Raw | ConvertFrom-Json
if ($data.version -ne '159.0.8154.113' -or $data.commit -ne 'd5259508ce2741a8a95a777bc5322901f84ffbf2' -or $data.target -ne 'content_shell') { throw 'Native Chromium pin changed unexpectedly' }
$bad = Join-Path $env:TEMP "cirrio-native-policy-$([guid]::NewGuid()).json"
try {
    '{"channel":"beta","version":"159.0.8154.113","source":"https://chromium.googlesource.com/chromium/src.git","commit":"d5259508ce2741a8a95a777bc5322901f84ffbf2","target":"content_shell","platform":"windows-x64","status":"proof-only"}' | Set-Content $bad
    try { & "$PSScriptRoot\..\scripts\chromium-native-policy.ps1" -Manifest $bad 2>$null; throw 'Beta manifest accepted' } catch { if ($_.Exception.Message -eq 'Beta manifest accepted') { throw } }
} finally { Remove-Item -LiteralPath $bad -Force -ErrorAction SilentlyContinue }
'Native Chromium manifest checks passed.'

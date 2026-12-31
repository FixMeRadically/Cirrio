$ErrorActionPreference = 'Stop'
$main = Get-Content "$PSScriptRoot/../engine/native/main.cc" -Raw
$window = Get-Content "$PSScriptRoot/../engine/native/window.cc" -Raw

foreach ($needle in @(
    'os_crypt_async::Init(local_state_.get())',
    'os_crypt_async::DPAPIKeyProvider',
    'params->enable_encrypted_cookies = true',
    'params->cookie_manager_params->block_third_party_cookies = true',
    'bool IsOffTheRecord() override { return off_the_record_; }',
    'os_crypt_async::InitWithExistingKey',
    'FLAG_WIN_EXCLUSIVE_WRITE',
    'base::PathService::Override(kCirrioChromiumData, profile_root_)',
    'base::SetExtraNoExecuteAllowedPath(kCirrioChromiumData)',
    'file_paths->cookie_database_name',
    'caller_origin.scheme() != "https"',
    'rfh->GetLastCommittedOrigin() != caller_origin',
    'device::AuthenticatorType::kWinNative',
    'if (mode != UIPresentation::kModal)',
    'if (visibility == content::Visibility::HIDDEN)',
    'rfh->IsErrorDocument()',
    'browser_.LockProfile()',
    '!net::IsCertStatusError(ssl.cert_status)')) {
    if (!$main.Contains($needle)) { throw "Missing Native security contract: $needle" }
}
$gn = Get-Content "$PSScriptRoot/../engine/native/BUILD.gn" -Raw
if ($gn -notmatch 'if \(app == "cirrio_authn_test"\)\s*\{\s*testonly = true\s*defines = \[ "CIRRIO_AUTHN_FIXTURE" \]') {
    throw 'Virtual credentials must use a separate test-only target'
}
$production = $main -replace '(?s)#if defined\(CIRRIO_AUTHN_FIXTURE\).*?#endif',''
if ($production -match 'FakeWinWebAuthnApi|ScopedOverride|trust_leafs|loopback\.der') {
    throw 'Test authenticator or trust override reachable in Preview'
}
foreach ($needle in @(
    'net::IsCertificateError(error.reason())',
    'PrepareErrorPage',
    "form-action 'none'")) {
    if (!$main.Contains($needle)) { throw "Missing Cirrio TLS error contract: $needle" }
}
foreach ($source in $main, $window) {
    if ($source -match '--(no-sandbox|disable-gpu-sandbox|ignore-certificate-errors)') {
        throw 'Unsafe Chromium launch or certificate bypass flag in Native source'
    }
}
'Native security source policy passed.'

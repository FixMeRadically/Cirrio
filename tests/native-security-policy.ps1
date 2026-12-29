$ErrorActionPreference = 'Stop'
$main = Get-Content "$PSScriptRoot/../engine/native/main.cc" -Raw
$window = Get-Content "$PSScriptRoot/../engine/native/window.cc" -Raw

foreach ($needle in @(
    'os_crypt_async::Init(local_state_.get())',
    'os_crypt_async::DPAPIKeyProvider',
    'params->enable_encrypted_cookies = true',
    'bool IsOffTheRecord() override { return off_the_record_; }',
    'os_crypt_async::InitWithExistingKey',
    'FLAG_WIN_EXCLUSIVE_WRITE',
    'file_paths->cookie_database_name',
    'caller_origin.scheme() != "https"',
    'rfh->GetLastCommittedOrigin() != caller_origin',
    'device::AuthenticatorType::kWinNative',
    '!net::IsCertStatusError(ssl.cert_status)')) {
    if (!$main.Contains($needle)) { throw "Missing Native security contract: $needle" }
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

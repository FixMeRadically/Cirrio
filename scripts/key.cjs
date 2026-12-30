const fs = require('node:fs')
const path = require('node:path')
const crypto = require('node:crypto')
const { execFileSync } = require('node:child_process')
function protect(action, data) {
  const cmd =
    'Add-Type -AssemblyName System.Security; $b=[Convert]::FromBase64String([Console]::ReadLine()); [Convert]::ToBase64String([Security.Cryptography.ProtectedData]::' +
    action +
    '($b,$null,"CurrentUser"))'
  return Buffer.from(
    execFileSync(
      path.join(process.env.SystemRoot, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe'),
      ['-NoProfile', '-NonInteractive', '-Command', cmd],
      {
        input: data.toString('base64') + '\n',
        windowsHide: true,
        encoding: 'utf8',
      },
    ).trim(),
    'base64',
  )
}
const configured = process.env.CIRRIO_SIGNING_KEY_FILE
const local = process.env.LOCALAPPDATA && path.join(process.env.LOCALAPPDATA, 'CirrioSigning')
const file = configured ?? (local && path.join(local, 'release.key'))
if (!file || !/^[a-z]:[\\/]/i.test(file)) throw Error('Expected a local absolute path to the protected key')
function requireOutsideCheckout(target) {
  const resolved = fs.realpathSync.native(target)
  const relative = path.relative(fs.realpathSync.native(path.join(__dirname, '..')), resolved)
  if (!path.isAbsolute(relative) && relative !== '..' && !relative.startsWith('..' + path.sep))
    throw Error('The configured key must be outside the checkout')
}
function signingKey() {
  if (!fs.lstatSync(file).isFile()) throw Error('Expected a regular protected key file')
  requireOutsideCheckout(file)
  const der = protect('Unprotect', fs.readFileSync(file))
  try {
    const key = crypto.createPrivateKey({ key: der, type: 'pkcs8', format: 'der' })
    const expected = crypto.createPublicKey(fs.readFileSync('public.pem'))
    if (key.asymmetricKeyType !== 'ed25519' || !expected.equals(crypto.createPublicKey(key)))
      throw Error('Unexpected signing identity')
    return key
  } finally {
    der.fill(0)
  }
}
if (process.argv[2] === 'init') {
  if (configured !== undefined) throw Error('External signing path configured')
  if (fs.existsSync('public.pem') || fs.existsSync(file) || fs.existsSync('.local/release.key'))
    throw Error('Key exists')
  fs.mkdirSync(path.dirname(file), { recursive: true })
  requireOutsideCheckout(path.dirname(file))
  const pair = crypto.generateKeyPairSync('ed25519')
  const der = pair.privateKey.export({ type: 'pkcs8', format: 'der' })
  try {
    fs.writeFileSync(file, protect('Protect', der), { flag: 'wx' })
  } finally {
    der.fill(0)
  }
  fs.writeFileSync(
    'public.pem',
    pair.publicKey.export({ type: 'spki', format: 'pem' }),
    { flag: 'wx' },
  )
} else if (process.argv[2] === 'check') {
  signingKey()
  console.log('Protected signing key matches public.pem')
} else if (process.argv[2] === 'native') {
  const { version } = require('../package.json')
  const pin = require('../engine/chromium.json')
  const { chromium, revision, installer, commit, version: packaged } = JSON.parse(fs.readFileSync('dist/native-preview.json'))
  const exe = fs.readFileSync('dist/Cirrio-Native-Preview.exe')
  const size = exe.length
  const digest = crypto.createHash('sha256').update(exe).digest('hex')
  if (size > 240 * 1024 * 1024 || !size || installer !== digest.toUpperCase() ||
      chromium !== pin.version || revision !== pin.previewRevision || commit !== pin.commit ||
      packaged !== version)
    throw Error('Native package mismatch or too large for legacy clients')
  const key = signingKey()
  const sign = message => crypto.sign(null, Buffer.from(message), key).toString('base64')
  const signature = sign(version + ':' + digest)
  const nativeSignature = sign(
    `Cirrio/native/windows-x64/v1:${version}:${chromium}:${revision}:${size}:${digest}`,
  )
  const data = JSON.stringify({ version, digest, signature, chromium, revision, size, nativeSignature })
  if (Buffer.byteLength(data) > 4096) throw Error('Manifest too large')
  for (const suffix of ['', '-offline'])
    fs.writeFileSync('dist/Cirrio-' + version + suffix + '.exe', exe)
  fs.writeFileSync('dist/cirrio.json', data)
} else if (process.argv.length === 2) {
  const { version } = require('../package.json')
  const exe = fs.readFileSync('dist/Cirrio-' + version + '-offline.exe')
  const digest = crypto.createHash('sha256').update(exe).digest('hex')
  const key = signingKey()
  const signature = crypto
    .sign(null, Buffer.from(version + ':' + digest), key)
    .toString('base64')
  const manifest = { version, digest, signature }
  if (
    !crypto.verify(
      null,
      Buffer.from(version + ':' + digest),
      fs.readFileSync('public.pem'),
      Buffer.from(signature, 'base64'),
    )
  )
    throw Error('Invalid signature')
  fs.writeFileSync('dist/cirrio.json', JSON.stringify(manifest))
} else {
  throw Error('Usage: node scripts/key.cjs [init|check|native]')
}

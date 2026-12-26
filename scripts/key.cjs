const fs = require('node:fs')
const crypto = require('node:crypto')
const { execFileSync } = require('node:child_process')
function protect(action, data) {
  const cmd =
    'Add-Type -AssemblyName System.Security; $b=[Convert]::FromBase64String([Console]::ReadLine()); [Convert]::ToBase64String([Security.Cryptography.ProtectedData]::' +
    action +
    '($b,$null,"CurrentUser"))'
  return Buffer.from(
    execFileSync(
      'powershell.exe',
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
const file = '.local/release.key'
if (process.argv[2] === 'init') {
  if (fs.existsSync('public.pem') || fs.existsSync(file))
    throw Error('Key exists')
  fs.mkdirSync('.local', { recursive: true })
  const pair = crypto.generateKeyPairSync('ed25519')
  fs.writeFileSync(
    file,
    protect(
      'Protect',
      pair.privateKey.export({ type: 'pkcs8', format: 'der' }),
    ),
    { flag: 'wx' },
  )
  fs.writeFileSync(
    'public.pem',
    pair.publicKey.export({ type: 'spki', format: 'pem' }),
    { flag: 'wx' },
  )
} else {
  const { version } = require('../package.json')
  const exe = fs.readFileSync('dist/Cirrio-' + version + '-offline.exe')
  const digest = crypto.createHash('sha256').update(exe).digest('hex')
  const key = crypto.createPrivateKey({
    key: protect('Unprotect', fs.readFileSync(file)),
    format: 'der',
    type: 'pkcs8',
  })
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
}
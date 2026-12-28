const test = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const os = require('node:os')
const { spawnSync } = require('node:child_process')

test('Signing path rejects missing, relative and in-tree key files', () => {
  for (const file of ['missing.key', 'https://invalid.test/key', path.resolve('public.pem')]) {
    const r = spawnSync(process.execPath, ['scripts/key.cjs', 'check'], {
      env: { ...process.env, CIRRIO_SIGNING_KEY_FILE: file }, encoding: 'utf8',
    })
    assert.equal(r.status, 1)
    assert.match(r.stderr, /outside the checkout|absolute path/)
  }
})

test('Windows DPAPI, external signing and wrong-key refusal', {
  skip: process.platform !== 'win32',
}, () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'cirrio-signing-'))
  const external = path.join(tmp, 'synthetic.key')
  const original = path.join(tmp, 'a')
  function run(cwd, args, file, ok = true) {
    const env = { ...process.env, LOCALAPPDATA: cwd + '-account' }
    delete env.CIRRIO_SIGNING_KEY_FILE
    if (file) env.CIRRIO_SIGNING_KEY_FILE = file
    const r = spawnSync(process.execPath, ['scripts/key.cjs', ...args], { cwd, env, encoding:'utf8' })
    assert.equal(r.status, ok ? 0 : 1, ok ? r.stderr : 'Expected failure')
  }
  try {
    for (const cwd of [original, path.join(tmp, 'b')]) {
      fs.mkdirSync(path.join(cwd, 'scripts'), { recursive: true })
      fs.copyFileSync('scripts/key.cjs', path.join(cwd, 'scripts/key.cjs'))
      run(cwd, ['init'])
    }
    run(original, ['check'])
    run(original, ['check'], external, false)
    fs.copyFileSync(path.join(tmp, 'b-account/CirrioSigning/release.key'), external)
    run(original, ['check'], external, false)
    fs.renameSync(path.join(tmp, 'a-account/CirrioSigning/release.key'), path.join(tmp, 'own.key'))
    const own = path.join(tmp, 'own.key')
    fs.mkdirSync(path.join(original, '.local'))
    fs.copyFileSync(own, path.join(original, '.local/release.key'))
    run(original, ['check'], undefined, false)
    run(original, ['check'], own)
    fs.writeFileSync(path.join(original, 'package.json'), '{"version":"1.0.0"}')
    fs.mkdirSync(path.join(original, 'dist'))
    const bytes = Buffer.from('local test installer')
    fs.writeFileSync(path.join(original, 'dist/Cirrio-1.0.0-offline.exe'), bytes)
    run(original, [], own)
    const m = JSON.parse(fs.readFileSync(path.join(original, 'dist/cirrio.json')))
    assert.ok(require('../scripts/verify-release.cjs')(m, '1.0.0', bytes, fs.readFileSync(path.join(original, 'public.pem'))))
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true })
  }
})

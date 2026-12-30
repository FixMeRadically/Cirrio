// Run from the repository root after signing, with the original v0.1.0 tag.
const fs = require('node:fs')
const path = require('node:path')
const { execFileSync } = require('node:child_process')
const crypto = require('node:crypto')
const assert = require('node:assert/strict')
const { Readable } = require('node:stream')
const { version } = require('../package.json')
const online = process.argv.includes('--online')
const dir = fs.mkdtempSync(path.resolve('dist/legacy-'))
const manifest = JSON.parse(fs.readFileSync('dist/cirrio.json'))
const exe = 'Cirrio-' + version + '.exe'
const base = 'https://github.com/FixMeRadically/Cirrio/releases/'
const urls = [base + 'latest/download/cirrio.json', base + 'download/v' + version + '/' + exe]
for (const name of ['updates.cjs', 'core.cjs', 'public.pem']) {
  fs.writeFileSync(path.join(dir, name), execFileSync('git', ['show', 'v0.1.0:' + name]))
}
const old = require(path.join(dir, 'updates.cjs'))
const verify = require('../scripts/verify-release.cjs')
const key = fs.readFileSync(path.join(dir, 'public.pem'))
const fetchOriginal = global.fetch
global.fetch = (url, opts) => {
  assert.equal(url, urls.shift())
  if (online) return fetchOriginal(url, opts)
  return new Response(Readable.toWeb(fs.createReadStream(path.join('dist',path.basename(url)))))
}
async function run() {
  assert.equal(manifest.version,version)
  assert.ok(old.valid(manifest))
  assert.ok(!old.valid({...manifest, version:'0.1.1'}))
  assert.ok(!old.valid({...manifest, digest:'0'.repeat(64)}))
  const { chromium, revision, size, digest } = manifest
  const verifyPin = rev => crypto.verify(null, Buffer.from(
    'Cirrio/native/windows-x64/v1:' + [version,chromium,rev,size,digest].join(':')),
    key, Buffer.from(manifest.nativeSignature,'base64'))
  assert.ok(verifyPin(revision))
  assert.ok(!verifyPin(revision+1))
  assert.ok(verify(manifest,version,fs.readFileSync('dist/Cirrio-'+version+'-offline.exe'),key))
  let ready = false
  await old.check({getVersion:()=> '0.1.0',getPath:()=>dir},(text,ok)=>{
    console.log(text)
    ready = !!ok
  })
  assert.ok(ready)
  assert.equal(urls.length,0)
  const target = path.join(dir,exe)
  assert.equal(fs.statSync(target).size, size)
  assert.ok(await old.verifyFile(target,manifest))
  console.log(target)
}
run().catch(e=>{console.error(e);process.exitCode=1})

/* Signed Cirrio updater. No package manager or third-party runtime is used. */
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const crypto = require('node:crypto')
const https = require('node:https')
const { spawnSync } = require('node:child_process')

const repo = 'FixMeRadically/Cirrio'
const root = path.resolve(__dirname, '..')
const current = JSON.parse(fs.readFileSync(path.join(root, 'package.json'))).version
const dryRun = process.argv.includes('--dry-run')

function request(url) {
  return new Promise((resolve, reject) => {
    https.get(url, { headers: { 'User-Agent': 'Cirrio-Updater/1' } }, response => {
      if (response.statusCode >= 300 && response.statusCode < 400 && response.headers.location)
        return request(response.headers.location).then(resolve, reject)
      if (response.statusCode !== 200) return reject(new Error(`HTTP ${response.statusCode}`))
      const chunks = []
      response.on('data', chunk => chunks.push(chunk))
      response.on('end', () => resolve(Buffer.concat(chunks)))
    }).on('error', reject)
  })
}

async function main() {
  const releases = JSON.parse(await request(`https://api.github.com/repos/${repo}/releases?per_page=20`))
  const release = releases.find(r => !r.draft && r.assets.some(a => a.name.endsWith('-offline.exe')))
  if (!release) throw new Error('В GitHub не найден готовый установщик Cirrio')
  const installerAsset = release.assets.find(a => a.name.endsWith('-offline.exe'))
  const manifestAsset = release.assets.find(a => a.name === 'cirrio.json')
  if (!manifestAsset) throw new Error('В релизе отсутствует манифест')
  const manifest = JSON.parse((await request(manifestAsset.browser_download_url)).toString('utf8'))
  if (!/^\d+\.\d+\.\d+$/.test(manifest.version) || manifest.version !== release.tag_name.slice(1))
    throw new Error('Версия манифеста не совпадает с тегом релиза')
  if (manifest.version === current) {
    console.log(`Cirrio ${current} уже последняя версия`)
    return
  }
  const publicKey = fs.readFileSync(path.join(root, 'public.pem'))
  const signed = crypto.verify(null, Buffer.from(`${manifest.version}:${manifest.digest}`), publicKey, Buffer.from(manifest.signature, 'base64'))
  if (!signed) throw new Error('Подпись манифеста Cirrio недействительна')
  const installer = await request(installerAsset.browser_download_url)
  const digest = crypto.createHash('sha256').update(installer).digest('hex')
  if (digest !== manifest.digest.toLowerCase() || installerAsset.digest !== `sha256:${digest}`)
    throw new Error('SHA-256 установщика не совпадает с манифестом GitHub')
  if (dryRun) {
    console.log(`Готово к установке Cirrio ${manifest.version}. SHA-256 проверен`)
    return
  }
  const file = path.join(os.tmpdir(), `Cirrio-${manifest.version}-offline.exe`)
  fs.writeFileSync(file, installer)
  const result = spawnSync(file, ['/S'], { stdio: 'inherit', windowsHide: true })
  if (result.error) throw result.error
  if (result.status !== 0) throw new Error(`Установщик завершился с кодом ${result.status}`)
  console.log(`Cirrio обновлён до ${manifest.version}`)
}

main().catch(error => { console.error(`Cirrio update: ${error.message}`); process.exitCode = 1 })

const fs = require('node:fs'),
  path = require('node:path'),
  crypto = require('node:crypto')
const { newer } = require('./core.cjs')
const base = 'https://github.com/FixMeRadically/Cirrio/releases/'
const pub = fs.readFileSync(path.join(__dirname, 'public.pem'))
function valid({ version, digest, signature }) {
  return (
    typeof version === 'string' &&
    typeof digest === 'string' &&
    /^[a-f0-9]{64}$/.test(digest) &&
    typeof signature === 'string' &&
    crypto.verify(
      null,
      Buffer.from(version + ':' + digest),
      pub,
      Buffer.from(signature, 'base64'),
    )
  )
}
async function download(url, limit, handle) {
  const res = await fetch(url, { signal: AbortSignal.timeout(180000) })
  if (!res.ok) throw Error('GitHub ' + res.status)
  const parts = []
  for await (const part of res.body) {
    limit -= part.byteLength
    if (limit < 0) throw Error('Размер файла превышен')
    if (handle) await handle.writeFile(part)
    else parts.push(part)
  }
  return Buffer.concat(parts)
}
let ready, checking
async function verifyFile(file, manifest) {
  const hash = crypto.createHash('sha256')
  try {
    for await (const part of fs.createReadStream(file)) hash.update(part)
    return hash.digest('hex') === manifest.digest
  } catch {
    return false
  }
}
async function check(app, notify) {
  if (checking || ready) return
  checking = true
  try {
    notify('Проверяю GitHub…')
    const manifest = JSON.parse(
      await download(base + 'latest/download/cirrio.json', 4096),
    )
    if (!valid(manifest)) throw Error('Неверная подпись')
    if (!newer(manifest.version, app.getVersion()))
      return notify('Установлена последняя версия')
    notify('Загружаю ' + manifest.version + '…')
    const name = 'Cirrio-' + manifest.version + '.exe'
    const file = path.join(app.getPath('userData'), name)
    if (!(await verifyFile(file, manifest))) {
      const tmp = file + '.' + crypto.randomUUID() + '.part'
      try {
        const handle = await fs.promises.open(tmp, 'wx')
        try {
          await download(
            base + 'download/v' + manifest.version + '/' + name,
            240 * 1024 * 1024,
            handle,
          )
        } finally {
          await handle.close()
        }
        if (!(await verifyFile(tmp, manifest)))
          throw Error('Ошибка проверки файла')
        await fs.promises.rename(tmp, file)
      } finally {
        await fs.promises.rm(tmp, { force: true })
      }
    }
    ready = { file, manifest }
    notify('Готова версия ' + manifest.version, true)
  } catch (e) {
    notify('Не удалось проверить обновление. ' + e.message)
  } finally {
    checking = false
  }
}
async function install(app) {
  if (!ready || !(await verifyFile(ready.file, ready.manifest)))
    throw Error('Файл не прошёл проверку')
  const child = require('node:child_process').spawn(ready.file, [], {
    detached: true,
    stdio: 'ignore',
  })
  child.once('spawn', () => {
    child.unref()
    app.quit()
  })
  child.once('error', () => {
    ready = null
  })
}
module.exports = { valid, check, install, verifyFile }

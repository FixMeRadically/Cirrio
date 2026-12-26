// Keep npm run update as a development entry point to the shipped updater.
const path = require('node:path')
const { spawnSync } = require('node:child_process')
const exe = path.resolve(__dirname, '../dist/Core/CirrioUpdate.exe')
const args = process.argv.includes('--dry-run') ? ['--dry-run'] : []
const result = spawnSync(exe, args, { encoding: 'utf8', windowsHide: true })
if (result.error) {
  console.error('Сначала собери Cirrio командой npm run build.', result.error.message)
}
if (result.stdout) process.stdout.write(result.stdout)
if (result.stderr) process.stderr.write(result.stderr)
process.exitCode = result.status ?? 1

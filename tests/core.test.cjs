const test = require('node:test')
const assert = require('node:assert/strict')
const { address, web, newer } = require('../core.cjs')
const { valid, verifyFile } = require('../updates.cjs')
const { defaults, fits, vacant } = require('../ui/grid.js')
test('разрешены только веб-адреса без учётных данных', () => {
  for (const s of [
    'file:///C:/Users',
    'data:text/html,test',
    'javascript:alert(1)',
    'https://me:password@site.com',
    'chrome://version',
    'ftp://site.com',
  ]) {
    assert.equal(web(s), false)
    assert.equal(address(s), null)
  }
  assert.equal(address('localhost:8080/a'), 'http://localhost:8080/a')
  assert.equal(address('пример.рф'), 'https://xn--e1afmkfd.xn--p1ai/')
})
test('поиск кодирует строку', () => {
  assert.equal(
    address('a & b', 'Google'),
    'https://www.google.com/search?q=a%20%26%20b',
  )
  assert.match(address('привет', '__proto__'), /^https:\/\/duckduckgo.com/)
})
test('монотонные стабильные версии', () => {
  assert.ok(newer('1.10.0', '1.9.9'))
  for (const v of ['1.0.0', '1.0.1-beta', '0.9.9', '../2.0.0', '1.0.0.8'])
    assert.ok(!newer(v, '1.0.0'))
})
test('отказ при подмене подписи или файла', async () => {
  const digest = '0'.repeat(64)
  assert.equal(valid({ version: '1.0.0', digest, signature: 'AAA=' }), false)
  assert.equal(await verifyFile(__filename, { digest }), false)
})
test('размещение, границы и пересечения', () => {
  const grid = defaults()
  grid.forEach((m, i) => assert.ok(fits(grid, m, i)))
  assert.equal(fits(grid, { ...grid[0], x: -1 }, 0), false)
  assert.equal(fits(grid, { ...grid[0], y: 2 }, 0), false)
  assert.equal(fits(grid, { ...grid[0], w: 12 }, 0), false)
  const slot = vacant(grid, { w: 3, h: 3 })
  assert.ok(fits(grid, slot))
  assert.equal(vacant(grid, { w: 12, h: 10 }), undefined)
})

test('локальное сокращение учитывает вопрос и ограничивает длину', () => {
  const { shorten } = require('../ui/grid.js')
  const s =
    'Повторяющийся материал. '.repeat(100) +
    'Ключевое предложение про астероид.'
  const output = shorten(s, 'Что за астероид?')
  assert.match(output, /астероид/)
  assert.ok(output.length <= 1400)
})

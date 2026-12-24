const test = require('node:test')
const assert = require('node:assert/strict')
const { defaults, fits, vacant } = require('../ui/grid.js')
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

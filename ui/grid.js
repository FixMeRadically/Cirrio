function fits(grid, item, skip = -1) {
  const { x, y, w, h } = item
  return (
    [x, y, w, h].every(Number.isInteger) &&
    x >= 0 &&
    y >= 0 &&
    w > 0 &&
    h > 0 &&
    x + w <= 12 &&
    y + h <= 10 &&
    !grid.some(
      (b, i) =>
        i !== skip &&
        x < b.x + b.w &&
        b.x < x + w &&
        y < b.y + b.h &&
        b.y < y + h,
    )
  )
}
function vacant(grid, item) {
  for (const y of [5, 6, 7, 8, 4, 3, 2, 1, 0, 9])
    for (let x = 0; x <= 12 - item.w; x++) {
      const slot = { ...item, x, y }
      if (fits(grid, slot)) return slot
    }
}
function defaults() {
  return [
    { type: 'clock', x: 3, y: 1, w: 6, h: 3 },
    { type: 'search', x: 2, y: 4, w: 8, h: 1 },
    ...[
      ['YouTube', 'youtube.com'],
      ['Telegram', 'web.telegram.org'],
      ['GitHub', 'github.com'],
      ['ChatGPT', 'chatgpt.com'],
      ['Figma', 'figma.com'],
      ['Музыка', 'music.yandex.ru'],
      ['Почта', 'mail.google.com'],
      ['Добавить', ''],
    ].map(([label, url], i) => ({
      label,
      url,
      type: url ? 'link' : 'add',
      x: i + 2,
      y: 5,
      w: 1,
      h: 2,
    })),
  ]
}
function shorten(text, query) {
  const words = (s) =>
    new Set(s.toLowerCase().match(/[\p{L}\p{N}]{4,}/gu) || [])
  const terms = words(query)
  const parts = text
    .split(/(?<=[.!?])\s+|\n+/)
    .map((s) => s.trim())
    .filter(Boolean)
  const freq = new Map()
  for (const s of parts)
    for (const w of words(s)) freq.set(w, (freq.get(w) || 0) + 1)
  const sorted = parts
    .map((s, i) => {
      const keys = words(s)
      let score = i === 0 ? 2 : 0
      for (const k of keys) score += terms.has(k) ? 30 : Math.log(freq.get(k))
      return { i, s, score: score / Math.sqrt(keys.size || 1) }
    })
    .sort((a, b) => b.score - a.score)
  const picked = []
  let left = 1400
  for (const p of sorted) {
    if (picked.length >= 6) break
    if (p.s.length + 1 > left && picked.length) continue
    picked.push(p)
    left -= p.s.length + 1
  }
  return picked
    .sort((a, b) => a.i - b.i)
    .map((x) => x.s)
    .join(' ')
    .slice(0, 1400)
}
if (typeof module !== 'undefined')
  module.exports = { fits, vacant, defaults, shorten }

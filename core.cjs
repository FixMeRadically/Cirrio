const engines = {
  DuckDuckGo: 'https://duckduckgo.com/?q=',
  Google: 'https://www.google.com/search?q=',
  Яндекс: 'https://ya.ru/search/?text=',
}
function web(url) {
  try {
    const u = new URL(url)
    return (
      ['https:', 'http:'].includes(u.protocol) && !u.username && !u.password
    )
  } catch {
    return false
  }
}
function address(value, engine) {
  const s = String(value).trim()
  if (!s || s.length > 8192) return null
  if (web(s)) return new URL(s).href
  const local = /^(localhost|127\.0\.0\.1|\[::1\])(:\d+)?([/?#]|$)/i.test(s)
  if (local || /^[^\s/:@]+\.[^\s/:@]+(:\d+)?([/?#]|$)/u.test(s)) {
    const url = (local ? 'http://' : 'https://') + s
    if (web(url)) return new URL(url).href
  }
  if (/^[a-z][\w+.-]*:/i.test(s)) return null
  return (
    (Object.hasOwn(engines, engine) ? engines[engine] : engines.DuckDuckGo) +
    encodeURIComponent(s)
  )
}
function newer(a, b) {
  const valid = /^\d{1,6}\.\d{1,6}\.\d{1,6}$/
  if (!valid.test(a) || !valid.test(b)) return false
  const x = a.split('.').map(Number),
    y = b.split('.').map(Number)
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i]
  return false
}
module.exports = { address, web, newer }

const host = 'io.cirrio.browser'
let connection
const storeTor = (tor) => chrome.storage.session.set({ tor })
async function check() {
  try {
    const r = await chrome.runtime.sendNativeMessage(host, { cmd: 'check' })
    const update = r.value || { text: r.error }
    await chrome.storage.local.set({ update })
    if (update.ready) chrome.action.setBadgeText({ text: '↑' })
  } catch {
    await chrome.storage.local.set({
      update: { text: 'Не удалось проверить GitHub' },
    })
  }
}
async function schedule() {
  await chrome.alarms.create('updates', {
    delayInMinutes: 0.5,
    periodInMinutes: 360,
  })
}
chrome.runtime.onInstalled.addListener(async () => {
  await schedule()
  check()
})
chrome.runtime.onStartup.addListener(async () => {
  await schedule()
  check()
})
chrome.alarms.onAlarm.addListener((a) => {
  if (a.name === 'updates') check()
})
chrome.runtime.onMessage.addListener((message, sender, respond) => {
  if (
    sender.id !== chrome.runtime.id ||
    !sender.url?.startsWith(chrome.runtime.getURL(''))
  )
    return
  if (message.cmd === 'check') {
    check().then(() => respond(true))
    return true
  }
  if (message.cmd === 'stop') {
    connection?.postMessage({ cmd: 'stop' })
    respond(true)
    return
  }
  if (message.cmd !== 'tor') return
  if (!connection) {
    const port = chrome.runtime.connectNative(host)
    connection = port
    storeTor({ progress: 0, mode: message.mode })
    port.onMessage.addListener((v) => storeTor(v))
    port.onDisconnect.addListener(async () => {
      connection = null
      const error = chrome.runtime.lastError
      if (error)
        await storeTor({
          error: 'Связь с Cirrio прервалась. Проверь установку.',
        })
      else {
        const { tor } = await chrome.storage.session.get('tor')
        if (!tor?.error) await storeTor({ done: true })
      }
    })
    port.postMessage(message)
  }
  respond(true)
})

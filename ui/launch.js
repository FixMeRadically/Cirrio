;(async () => {
  const p = new URLSearchParams(location.search)
  const key = p.get('key')
  if (!/^Cirrio[a-f0-9]{24}$/.test(key)) return
  try {
    document.title = key + 'web'
    let tab
    for (let attempt = 0; attempt < 20 && !tab; attempt++) {
      tab = await chrome.tabs.getCurrent().catch(() => null)
      if (!tab) {
        const win = await chrome.windows.getCurrent().catch(() => null)
        const tabs = win
          ? await chrome.tabs.query({ windowId: win.id }).catch(() => [])
          : []
        tab = tabs.find((item) => item.url?.includes('/launch.html?'))
      }
      if (!tab) await new Promise((resolve) => setTimeout(resolve, 50))
    }
    if (!tab) throw Error('tab-not-found')
    p.set('content', tab.windowId)
    p.set('start', tab.id)
    history.replaceState(null, '', 'blank.html')
    await chrome.windows.create({
      type: 'popup',
      url: chrome.runtime.getURL('index.html?' + p),
      focused: false,
    })
  } catch (error) {
    document.title = key + 'err-' + String(error).slice(0, 60)
  }
})()

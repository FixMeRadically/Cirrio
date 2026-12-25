;(async () => {
  const p = new URLSearchParams(location.search)
  const key = p.get('key')
  if (!/^Cirrio[a-f0-9]{24}$/.test(key)) return
  document.title = key + 'web'
  history.replaceState(null, '', 'blank.html')
  const tab = await chrome.tabs.getCurrent()
  p.set('content', tab.windowId)
  p.set('start', tab.id)
  await chrome.windows.create({
    type: 'popup',
    url: chrome.runtime.getURL('index.html?' + p),
    focused: false,
  })
})()

const {
  app,
  BrowserWindow,
  WebContentsView,
  ipcMain,
  session,
  Menu,
  dialog,
} = require('electron')
const path = require('node:path')
const { address, web } = require('./core.cjs')
const services = require('./services.cjs'),
  updates = require('./updates.cjs')
const smoke = !app.isPackaged && process.env.CIRRIO_TEST === '1'
if (smoke) app.setPath('userData', path.resolve('.local/test-profile'))
app.enableSandbox()
app.commandLine.appendSwitch(
  'force-webrtc-ip-handling-policy',
  'disable_non_proxied_udp',
)
app.commandLine.appendSwitch('disable-quic')
let win,
  normal,
  active,
  seq = 0,
  panel = '',
  tabs = [],
  update = 'Ожидает проверки',
  ready = false,
  focus = ''
const byId = (id) => tabs.find((t) => t.id === id)
const sleeping = new WeakMap()
const selected = () => byId(active)
const chrome = {
  sandbox: true,
  contextIsolation: true,
  nodeIntegration: false,
  webSecurity: true,
  webviewTag: false,
}
function layout() {
  if (!win || win.isDestroyed()) return
  const [width, height] = win.getContentSize()
  for (const t of tabs)
    if (t.view) {
      const show = t.id === active && !t.error
      t.view.setVisible(show)
      if (show)
        t.view.setBounds({
          x: 8,
          y: 112,
          width: width - 16 - (panel ? 366 : 0),
          height: height - 120,
        })
    }
}
function refresh() {
  if (!win || win.isDestroyed()) return
  layout()
  win.webContents.send('state', {
    active,
    panel,
    version: app.getVersion(),
    update,
    ready,
    keys: services.status(),
    focus,
    tabs: tabs.map(({ view, ...t }) => {
      const wc = view?.webContents
      return {
        ...t,
        back: wc?.navigationHistory.canGoBack(),
        forward: wc?.navigationHistory.canGoForward(),
        loading: wc?.isLoadingMainFrame(),
        sound: wc?.isCurrentlyAudible(),
      }
    }),
  })
  focus = ''
}
function notify(text, ok = false) {
  update = text
  ready = ok
  refresh()
}
function protect(s, privateTab = false) {
  s.setPermissionCheckHandler(() => false)
  s.setPermissionRequestHandler((wc, p, cb) => cb(false))
  s.setDevicePermissionHandler(() => false)
  s.webRequest.onBeforeRequest((d, cb) => {
    const allowed = web(d.url) || /^(blob:|data:|wss?:|about:blank)/.test(d.url)
    cb({ cancel: !allowed || (d.resourceType === 'mainFrame' && !web(d.url)) })
  })
  s.on('will-download', (event, item, wc) => {
    if (privateTab || wc !== selected()?.view?.webContents) {
      event.preventDefault()
      return
    }
    const filename = path
      .basename(item.getFilename())
      .replace(/[<>:"|?*]/g, '_')
    const file = dialog.showSaveDialogSync(win, {
      title: 'Сохранить загрузку',
      defaultPath: path.join(app.getPath('downloads'), filename),
    })
    if (file) item.setSavePath(file)
    else event.preventDefault()
  })
}
function controls(wc) {
  wc.on('before-input-event', (event, k) => {
    if (k.type !== 'keyDown') return
    const code = k.code
    if (k.control && !k.alt) {
      const action = {
        KeyT: 'new',
        KeyW: 'close',
        KeyL: 'focus',
        KeyR: 'reload',
        Tab: 'cycle',
        KeyD: 'bookmark',
        Equal: 'plus',
        Minus: 'minus',
        Digit0: 'reset',
      }[code]
      if (action) {
        event.preventDefault()
        command(action, k.shift).catch(() => {})
      }
    } else if (k.alt && ['ArrowLeft', 'ArrowRight'].includes(code)) {
      event.preventDefault()
      command(code === 'ArrowLeft' ? 'back' : 'forward')
    } else if (k.key === 'Escape' && panel) {
      panel = ''
      refresh()
    } else if (k.key === 'F5') command('reload')
  })
}
function dispose(t) {
  if (!t.view) return
  const view = t.view
  delete t.view
  win.contentView.removeChildView(view)
  if (!view.webContents.isDestroyed())
    view.webContents.close({ waitForBeforeUnload: false })
}
function start(port = 0, url = '') {
  const t = { id: ++seq, title: 'Новая вкладка', url: '', tor: port, error: '' }
  tabs.push(t)
  select(t)
  if (url) navigate(t, url)
}
function select(t) {
  if (!t) return
  active = t.id
  panel = ''
  focus = t.url ? '' : 'search'
  if (t.sleeping) {
    t.sleeping = false
    navigate(t, t.url)
  }
  refresh()
  if (t.view) t.view.webContents.focus()
  else win.webContents.focus()
}
async function navigate(t, url) {
  if (!web(url)) return
  t.url = url
  t.error = ''
  t.title = new URL(url).hostname
  if (!t.view) {
    let s = normal
    if (t.tor) {
      s = session.fromPartition('socks-' + t.id + '-' + Date.now(), {
        cache: false,
      })
      protect(s, true)
      try {
        await s.setProxy({
          mode: 'fixed_servers',
          proxyRules: 'socks5://127.0.0.1:' + t.tor,
          proxyBypassRules: '<-loopback>',
        })
      } catch {
        t.error = 'Не удалось настроить SOCKS5'
        refresh()
        return
      }
      if (!byId(t.id) || !t.url || t.view) return
      url = t.url
    }
    const view = new WebContentsView({
      webPreferences: { ...chrome, session: s, disableDialogs: true },
    })
    t.view = view
    win.contentView.addChildView(view)
    const wc = view.webContents
    controls(wc)
    const live =
      (fn) =>
      (...args) => {
        if (t.view === view) {
          fn?.(...args)
          refresh()
        }
      }
    wc.on('will-navigate', (e, u) => {
      if (!web(u)) e.preventDefault()
    })
    wc.on('will-redirect', (e, u) => {
      if (!web(u)) e.preventDefault()
    })
    wc.setWindowOpenHandler(({ url, disposition }) => {
      if (
        t === selected() &&
        web(url) &&
        ['foreground-tab', 'background-tab', 'new-window'].includes(disposition)
      )
        setImmediate(() => {
          if (selected() === t) start(t.tor, url)
        })
      return { action: 'deny' }
    })
    wc.on(
      'did-start-navigation',
      live((e, u, same, main) => {
        if (main && web(u)) {
          t.url = u
          t.error = ''
        }
      }),
    )
    wc.on(
      'did-navigate',
      live((e, u) => {
        if (web(u)) {
          t.url = u
          t.error = ''
        }
      }),
    )
    wc.on(
      'did-navigate-in-page',
      live((e, u, main) => {
        if (main && web(u)) t.url = u
      }),
    )
    wc.on(
      'did-stop-loading',
      live(() => {
        if (web(wc.getURL()) && !t.error) t.url = wc.getURL()
      }),
    )
    wc.on(
      'page-title-updated',
      live((e, title) => {
        t.title = title.slice(0, 120)
      }),
    )
    wc.on('audio-state-changed', live())
    wc.on(
      'did-fail-load',
      live((e, n, msg, u, main) => {
        if (main && n !== -3) t.error = msg || String(n)
      }),
    )
    wc.on(
      'render-process-gone',
      live(() => {
        t.error = 'Вкладка остановлена'
      }),
    )
  }
  refresh()
  const history = sleeping.get(t)
  sleeping.delete(t)
  try {
    if (history) await t.view.webContents.navigationHistory.restore(history)
    else await t.view.webContents.loadURL(url)
  } catch (e) {
    if (t.view && e.code !== 'ERR_ABORTED' && t.url === url) {
      t.error = e.code || 'Ошибка загрузки'
      refresh()
    }
  }
}
async function command(action, data) {
  const t = selected(),
    wc = t?.view?.webContents
  switch (action) {
    case 'sleep': {
      let count = 0
      for (const other of tabs) {
        const page = other.view?.webContents
        if (
          !page ||
          other === t ||
          other.tor ||
          other.error ||
          page.isLoading() ||
          page.isCurrentlyAudible()
        )
          continue
        const history = page.navigationHistory
        const entries = history.getAllEntries()
        if (!entries.length || entries.some((e) => !web(e.url))) continue
        sleeping.set(other, { entries, index: history.getActiveIndex() })
        dispose(other)
        other.sleeping = true
        count++
      }
      refresh()
      return count
    }
    case 'new':
      start(t.tor)
      return
    case 'plain':
      start()
      return
    case 'tor':
      start(data === 9150 ? 9150 : 9050)
      return
    case 'select':
      select(byId(data))
      return
    case 'cycle':
      select(
        tabs[(tabs.indexOf(t) + (data ? -1 : 1) + tabs.length) % tabs.length],
      )
      return
    case 'close': {
      const item = typeof data === 'number' ? byId(data) : t
      if (!item) return
      const i = tabs.indexOf(item)
      tabs.splice(i, 1)
      dispose(item)
      if (!tabs.length) start()
      else if (t === item) select(tabs[Math.min(i, tabs.length - 1)])
      else refresh()
      return
    }
    case 'go': {
      const url = address(data.value, data.engine)
      if (!url) throw Error('Разрешены только HTTP и HTTPS')
      panel = ''
      navigate(t, url)
      break
    }
    case 'home':
      dispose(t)
      t.url = ''
      t.error = ''
      t.title = 'Новая вкладка'
      select(t)
      return
    case 'reload':
      if (t.error) navigate(t, t.url)
      else if (wc) wc.isLoading() ? wc.stop() : wc.reload()
      break
    case 'back':
      if (wc?.navigationHistory.canGoBack()) wc.navigationHistory.goBack()
      break
    case 'forward':
      if (wc?.navigationHistory.canGoForward()) wc.navigationHistory.goForward()
      break
    case 'plus':
    case 'minus':
    case 'reset':
      if (wc)
        wc.setZoomLevel(
          action === 'reset'
            ? 0
            : Math.min(
                5,
                Math.max(
                  -5,
                  wc.getZoomLevel() + (action === 'plus' ? 0.5 : -0.5),
                ),
              ),
        )
      break
    case 'focus':
    case 'bookmark':
      win.webContents.focus()
      focus = action === 'bookmark' ? 'bookmark' : t.url ? 'address' : 'search'
      break
    case 'panel':
      panel = data
      win.webContents.focus()
      break
    case 'save':
      services.save(data.name, data.value)
      break
    case 'extract':
    case 'ask':
    case 'music':
    case 'translate':
      return services.run(t, action, data)
    case 'check':
      return updates.check(app, notify)
    case 'install':
      if (app.isPackaged) return updates.install(app)
      return
    case 'min':
      win.minimize()
      return
    case 'max':
      win.isMaximized() ? win.unmaximize() : win.maximize()
      return
    case 'quit':
      win.close()
      return
  }
  refresh()
}
app.whenReady().then(async () => {
  Menu.setApplicationMenu(null)
  normal = session.fromPartition('persist:sites')
  protect(normal)
  win = new BrowserWindow({
    width: 1420,
    height: 890,
    minWidth: 900,
    minHeight: 620,
    frame: false,
    show: false,
    backgroundColor: '#d9dce1',
    icon: path.join(__dirname, 'ui/icon.png'),
    webPreferences: { ...chrome, preload: path.join(__dirname, 'preload.cjs') },
  })
  const ui = win.webContents
  controls(ui)
  ui.on('will-navigate', (e) => e.preventDefault())
  ui.setWindowOpenHandler(() => ({ action: 'deny' }))
  ipcMain.handle('command', async (e, action, data) => {
    if (e.sender !== ui || e.senderFrame !== ui.mainFrame)
      throw Error('Forbidden')
    try {
      return { value: await command(action, data) }
    } catch (err) {
      return { error: err.message }
    }
  })
  win.on('resize', layout)
  win.on('closed', () => {
    for (const t of tabs) t.view?.webContents.close()
    app.quit()
  })
  if (smoke)
    await session.defaultSession.clearStorageData({
      storages: ['localstorage'],
    })
  await win.loadFile('ui/index.html')
  start()
  if (smoke) require('./tests/smoke.cjs')({ win, command, selected, tabs })
  else win.show()
  if (app.isPackaged) {
    setTimeout(() => updates.check(app, notify), 15000)
    setInterval(() => updates.check(app, notify), 6 * 3600000)
  }
})

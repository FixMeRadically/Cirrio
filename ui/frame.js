if (framed)
  startFrame().catch((e) => {
    document.title = frameParams.get('key') + 'ui-home'
    toast(e.message)
  })

async function startFrame() {
  const id = Number(frameParams.get('content')),
    key = frameParams.get('key')
  const blank = chrome.runtime.getURL('blank.html')
  const homeUrl = chrome.runtime.getURL('index.html')
  const isHome = (t) =>
    [blank, homeUrl, 'chrome://newtab/', 'brave://newtab/'].includes(t.url) ||
    t.url?.startsWith(chrome.runtime.getURL('launch.html?'))
  const isWeb = (t) => /^https?:\/\//.test(t?.url)
  const bar = $('#address')
  let current,
    all = [],
    lastKey = '',
    revision = 0,
    serial = 0,
    raw = false,
    dragged,
    launching = true
  const emit = (cmd = '') => {
    const mode =
      !current || isHome(current)
        ? 'home'
        : raw
          ? 'access'
          : state.panel
            ? 'side'
            : 'web'
    document.title = key + 'ui-' + mode + '-' + cmd + '-' + ++serial
  }
  const wrap =
    (fn) =>
    async (...args) => {
      try {
        return await fn(...args)
      } catch (e) {
        toast(e.message)
      }
    }
  const command = (shape, title, fn) => btn(shape, title, wrap(fn))
  const closePanel = () => {
    if (state.panel) render('')
  }
  const navigate = async (url) => {
    raw = false
    closePanel()
    if (!current) return
    if ($('dialog').open) $('dialog').close()
    await chrome.tabs.update(current.id, { url })
  }
  const newTab = async (url = blank) => {
    raw = false
    closePanel()
    await chrome.tabs.create({ windowId: id, url, active: true })
  }
  const remove = async (t) => {
    if (all.length === 1) await newTab()
    await chrome.tabs.remove(t.id)
  }
  const layout = () => {
    const home = !current || isHome(current)
    $('main').hidden = !home
    if (home) raw = false
    if (state.panel) raw = false
    document.body.classList.toggle('has-site', !home)
    document.body.classList.toggle('access', raw)
    $('aside').style.setProperty('--top', '112px')
    for (const node of document.querySelectorAll('[data-panel]'))
      node.classList.toggle('chosen', node.dataset.panel === state.panel)
    emit()
  }
  frame = { id, navigate, layout }
  Object.assign(types, {
    menu: ['MoreHorizontal', 'Меню'],
    history: ['Clock3', 'История'],
    downloads: ['Download', 'Загрузки'],
    site: ['Shield', 'О странице'],
    tabs: ['Layers3', 'Вкладки'],
  })
  const side = (name, fn) => {
    panels[name] = fn
  }
  const tool = (name) => {
    const [shape, title] = types[name]
    const b = command(shape, title, () => panel(name))
    b.dataset.panel = name
    return b
  }
  function access() {
    if (!current || isHome(current)) return toast('Сначала открой сайт')
    closePanel()
    raw = !raw
    layout()
  }
  const toggleTheme = () => {
    cfg.dark = !cfg.dark
    paint()
    draw()
    render('')
  }
  const zoom = async (delta) => {
    const z = await chrome.tabs.getZoom(current.id)
    await chrome.tabs.setZoom(
      current.id,
      delta === 0
        ? 0
        : Math.min(3, Math.max(0.4, Math.round((z + delta) * 10) / 10)),
    )
    showZoom()
  }
  async function showZoom() {
    const out = $('#scale')
    if (out && current)
      out.textContent =
        Math.round(100 * (await chrome.tabs.getZoom(current.id))) + '%'
  }
  function entry(shape, label, handler, shortcut = '') {
    const b = action(shape, label, wrap(handler))
    b.className = 'entry'
    b.append(el('small', '', shortcut))
    return b
  }
  function items(n, rows, empty) {
    const list = el('div', 'results')
    if (!rows.length) list.append(text(empty))
    for (const item of rows) {
      const b = el('button', 'resultItem')
      b.title = item.url || item.title
      b.append(icon(item.shape || 'Globe'))
      const words = el('div')
      words.append(
        el('b', '', item.title || item.url),
        el('small', '', item.subtitle || item.url || ''),
      )
      b.append(words)
      b.onclick = wrap(item.fn || (() => navigate(item.url)))
      list.append(b)
    }
    n.append(list)
  }
  const linkRows = (rows) => rows.filter((r) => isWeb(r)).slice(0, 100)
  function searchable(n, loader, empty) {
    const [, q] = field('Фильтр')
    q.placeholder = 'Найти…'
    const holder = el('div')
    n.append(q, holder)
    let seq = 0
    q.oninput = wrap(async () => {
      const rev = ++seq
      const rows = await loader(q.value)
      if (seq !== rev) return
      holder.replaceChildren()
      items(holder, rows, empty)
    })
    q.oninput()
  }
  side('menu', (n) => {
    const amount = action(null, '100%', () => zoom(0))
    amount.id = 'scale'
    const scale = row(
      command('Minus', 'Уменьшить', () => zoom(-0.1)),
      amount,
      command('Plus', 'Увеличить', () => zoom(0.1)),
    )
    const line = row(el('span', '', 'Масштаб'), scale)
    line.classList.add('between', 'scaleLine')
    n.append(
      entry('Plus', 'Новая вкладка', () => newTab(), 'Ctrl+T'),
      entry(
        'Undo2',
        'Вернуть закрытую',
        async () => {
          closePanel()
          await chrome.sessions.restore()
        },
        'Ctrl+Shift+T',
      ),
      entry('Layers3', 'Все вкладки', () => panel('tabs'), String(all.length)),
      line,
      entry('Bookmark', 'Закладки', () => panel('marks')),
      entry('Clock3', 'История', () => panel('history')),
      entry('Download', 'Загрузки', () => panel('downloads')),
      entry('Box', 'Расширения', () => panel('media')),
      entry('Shield', 'Окно через Tor', () => panel('privacy')),
      entry(
        cfg.dark ? 'Sun' : 'Moon',
        cfg.dark ? 'Светлая тема' : 'Тёмная тема',
        toggleTheme,
      ),
      entry('Settings', 'Настройки', () => panel('settings')),
    )
    showZoom()
  })
  side('history', (n) =>
    searchable(
      n,
      async (text) =>
        linkRows(
          await chrome.history.search({ text, maxResults: 150, startTime: 0 }),
        ).map((x) => ({
          ...x,
          subtitle:
            new Date(x.lastVisitTime).toLocaleString('ru') +
            '  ·  ' +
            new URL(x.url).hostname,
        })),
      'Здесь появятся посещённые сайты',
    ),
  )
  side('marks', (n) => {
    n.append(entry('BookmarkPlus', 'Сохранить страницу', bookmark))
    searchable(
      n,
      async (query) =>
        linkRows(
          query
            ? await chrome.bookmarks.search(query)
            : await chrome.bookmarks.getRecent(150),
        ).map((x) => ({ ...x, shape: 'Bookmark' })),
      'Закладок пока нет',
    )
    n.append(
      entry('Settings2', 'Управление папками', () =>
        openTab('chrome://bookmarks/'),
      ),
    )
  })
  side('tabs', (n) => {
    items(
      n,
      all.map((t) => ({
        title: titleOf(t),
        subtitle: t.audible
          ? 'Воспроизводится звук'
          : t.discarded
            ? 'Выгружена'
            : isHome(t)
              ? 'Cirrio'
              : t.url,
        shape: t.id === current.id ? 'Check' : 'Globe',
        fn: () => selectTab(t),
      })),
      '',
    )
    n.append(
      entry(
        current.pinned ? 'X' : 'Pin',
        current.pinned ? 'Открепить вкладку' : 'Закрепить вкладку',
        async () => {
          await chrome.tabs.update(current.id, { pinned: !current.pinned })
          closePanel()
        },
      ),
      entry('Copy', 'Дублировать', async () => {
        await chrome.tabs.duplicate(current.id)
        closePanel()
      }),
      entry(
        'Volume2',
        current.mutedInfo?.muted ? 'Включить звук' : 'Выключить звук',
        async () => {
          await chrome.tabs.update(current.id, {
            muted: !current.mutedInfo?.muted,
          })
          closePanel()
        },
      ),
    )
  })
  side('downloads', async (n) => {
    n.append(
      entry('Download', 'Открыть папку загрузок', () =>
        chrome.downloads.showDefaultFolder(),
      ),
    )
    const rows = await chrome.downloads.search({
      orderBy: ['-startTime'],
      limit: 60,
    })
    items(
      n,
      rows.map((r) => ({
        shape: 'Download',
        title: r.filename.split(/[\\/]/).pop() || 'Загрузка',
        subtitle:
          r.state === 'complete'
            ? 'Показать в папке'
            : r.state === 'interrupted'
              ? 'Прервано'
              : 'Загружается…',
        fn: () => chrome.downloads.show(r.id),
      })),
      'Пока нет загрузок',
    )
  })
  side('site', (n) => {
    const t = current
    if (!isWeb(t)) return n.append(text('Внутренняя страница браузера'))
    const u = new URL(t.url)
    n.append(
      heading(u.host),
      text(
        u.protocol === 'https:'
          ? 'Страница запрошена по HTTPS. Проверь предупреждения о сертификате перед вводом данных.'
          : 'HTTP не защищает передаваемые данные.',
      ),
      entry('Copy', 'Скопировать адрес', async () => {
        await navigator.clipboard.writeText(t.url)
        toast('Скопировано')
      }),
      entry('SlidersHorizontal', 'Разрешения сайта', () =>
        openTab(
          'chrome://settings/content/siteDetails?site=' +
            encodeURIComponent(u.origin),
        ),
      ),
      entry('Shield', 'Сертификат и защита сайта', access),
    )
  })
  side('media', (n) => {
    n.append(
      heading('Shazam'),
      text(
        'Открой панель расширений и нажми значок Shazam на вкладке с музыкой.',
      ),
      entry('AudioLines', 'Показать панель расширений', access),
      heading('[VOT] · Voice Over Translation'),
      text(
        'Озвучка и субтитры доступны в самом плеере на поддерживаемых сайтах.',
      ),
      entry('Box', 'Управление расширениями', () =>
        openTab('chrome://extensions/'),
      ),
    )
  })
  const selectTab = async (t) => {
    raw = false
    closePanel()
    await chrome.tabs.update(t.id, { active: true })
  }
  const titleOf = (t) =>
    isHome(t) ? 'Новая вкладка' : t.title || t.url || 'Загрузка…'
  function drawTabs() {
    const key = JSON.stringify(
      all.map((t) => [
        t.id,
        titleOf(t),
        t.active,
        t.pinned,
        t.audible,
        t.discarded,
        t.status,
        t.mutedInfo?.muted,
      ]),
    )
    if (key === lastKey) return
    lastKey = key
    const nav = $('#tabs')
    nav.replaceChildren(
      ...all.map((t) => {
        const a = el('div', 'tab' + (t.active ? ' active' : ''))
        a.title = titleOf(t)
        a.tabIndex = 0
        a.draggable = true
        a.setAttribute('role', 'tab')
        a.setAttribute('aria-selected', t.active)
        a.append(
          icon(
            t.pinned
              ? 'Pin'
              : t.audible
                ? 'Volume2'
                : t.discarded
                  ? 'Moon'
                  : isHome(t)
                    ? 'Grid2x2'
                    : 'Globe',
          ),
          el('span', '', titleOf(t)),
          command('X', 'Закрыть', (e) => {
            e.stopPropagation()
            return remove(t)
          }),
        )
        a.onclick = () => selectTab(t)
        a.onkeydown = (e) => {
          if (e.key === 'Enter' && e.target === a) selectTab(t)
        }
        a.onauxclick = (e) => {
          if (e.button === 1) remove(t)
        }
        a.oncontextmenu = (e) => {
          e.preventDefault()
          selectTab(t).then(() => render('tabs'))
        }
        a.ondragstart = () => (dragged = t.id)
        a.ondragend = () => (dragged = null)
        a.ondragover = (e) => {
          if (dragged) e.preventDefault()
        }
        a.ondrop = (e) => {
          e.preventDefault()
          if (dragged) chrome.tabs.move(dragged, { index: t.index })
        }
        return a
      }),
    )
    nav.querySelector('.active')?.scrollIntoView({ inline: 'nearest' })
  }
  const saved = async (t) =>
    isWeb(t) ? await chrome.bookmarks.search({ url: t.url }) : []
  const star = command('Star', 'Закладка · Ctrl+D', bookmark)
  async function bookmark() {
    const t = current
    if (!isWeb(t)) return toast('Открой сайт для добавления закладки')
    const [existing] = await saved(t)
    if (existing) {
      await chrome.bookmarks.remove(existing.id)
      toast('Закладка удалена')
    } else {
      await chrome.bookmarks.create({ title: t.title, url: t.url })
      toast('Закладка добавлена')
    }
    if (state.panel === 'marks') render('marks')
    update()
  }
  const goBack = command('ArrowLeft', 'Назад · Alt+←', () =>
    chrome.tabs.goBack(current.id).catch(() => toast('Начало истории')),
  )
  const goNext = command('ArrowRight', 'Вперёд · Alt+→', () =>
    chrome.tabs.goForward(current.id).catch(() => toast('Конец истории')),
  )
  const reload = command('RotateCw', 'Обновить · Ctrl+R', () =>
    chrome.tabs.reload(current.id),
  )
  function addressValue(t) {
    return !t || isHome(t) ? '' : t.url || ''
  }
  async function update() {
    const rev = ++revision
    const tabs = await chrome.tabs.query({ windowId: id })
    if (rev !== revision || !tabs.length) return
    all = tabs
    const next = all.find((t) => t.active)
    if (!next) return
    const changed = next.id !== current?.id || next.url !== current?.url
    if (changed) {
      if (current?.id !== next.id) {
        resetEdit()
        draw()
      }
      raw = false
      if (state.panel === 'site') render('')
      bar.value = addressValue(next)
    }
    current = next
    const home = isHome(current)
    drawTabs()
    $('#site').replaceChildren(
      icon(
        home
          ? 'Search'
          : current.url?.startsWith('https:')
            ? 'Shield'
            : 'Globe',
      ),
    )
    reload.classList.toggle('loading', current.status === 'loading')
    reload.disabled = home
    star.disabled = !isWeb(current)
    layout()
    const found = await saved(current)
    if (rev === revision)
      star.firstChild.style.fill = found.length ? 'currentColor' : 'none'
  }
  $('#tabs').hidden = false
  $('#tabs').onwheel = (e) => ($('#tabs').scrollLeft += e.deltaY)
  $('#system').hidden = false
  $('#bar').hidden = false
  $('#brand').onclick = () => newTab()
  $('#nav').append(
    goBack,
    goNext,
    reload,
    command('House', 'На стартовую', () => navigate(blank)),
  )
  $('#barEnd').append(star, tool('downloads'), tool('marks'))
  $('#site').onclick = () => panel('site')
  $('#url').onsubmit = wrap(async (e) => {
    e.preventDefault()
    const url = await resolve(bar.value, cfg.engine)
    bar.blur()
    await navigate(url)
  })
  bar.onfocus = () => bar.select()
  bar.onblur = () => (bar.value = addressValue(current))
  $('#tools').replaceChildren(
    tool('media'),
    tool('ai'),
    tool('privacy'),
    tool('settings'),
    tool('menu'),
  )
  const extra = el('div', 'newButtons')
  extra.append(
    command('Plus', 'Новая вкладка · Ctrl+T', () => newTab()),
    tool('tabs'),
  )
  $('#tabs').after(extra)
  $('#system').append(
    ...[
      ['Minus', 'Свернуть', 'min'],
      ['Square', 'Развернуть', 'max'],
      ['X', 'Закрыть окно', 'close'],
    ].map(([shape, label, cmd]) => {
      const b = command(shape, label, () => emit(cmd))
      b.classList.add('glass')
      return b
    }),
  )
  $('.drag').onmousedown = (e) => {
    if (e.button === 0) emit(e.detail === 2 ? 'max' : 'drag')
  }
  const done = action('X', 'Скрыть панель движка', access)
  done.id = 'endAccess'
  $('#barEnd').prepend(done)
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      bar.blur()
      raw = false
      layout()
    }
    if ((e.ctrlKey && e.code === 'KeyL') || e.code === 'F8') {
      e.preventDefault()
      bar.focus()
      bar.select()
    }
    if (e.ctrlKey && e.code === 'KeyT') {
      e.preventDefault()
      newTab()
    }
  })
  document.body.classList.add('frame')
  for (const event of [
    'onActivated',
    'onUpdated',
    'onRemoved',
    'onCreated',
    'onMoved',
    'onAttached',
    'onDetached',
    'onReplaced',
  ]) {
    chrome.tabs[event].addListener((...args) => {
      if (
        (event === 'onUpdated' && args[2]?.windowId !== id) ||
        (event === 'onCreated' && args[0]?.windowId !== id)
      )
        return
      if (!launching) refresh()
    })
  }
  let timer
  function refresh() {
    clearTimeout(timer)
    timer = setTimeout(() => update().catch(() => {}), 40)
  }
  chrome.bookmarks.onCreated.addListener(refresh)
  chrome.bookmarks.onRemoved.addListener(refresh)
  chrome.windows.onRemoved.addListener((win) => {
    if (win === id) window.close()
  })
  emit()
  await update()
  launching = false
  if (!localStorage.getItem('welcome-2') && !frameParams.has('test')) welcome()
  if (frameParams.has('url') && /^https?:\/\//.test(frameParams.get('url')))
    await navigate(frameParams.get('url'))
}

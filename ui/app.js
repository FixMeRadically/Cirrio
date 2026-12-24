const $ = (s) => document.querySelector(s)
const el = (tag, cls = '', txt = '') => {
  const n = document.createElement(tag)
  n.className = cls
  n.textContent = txt
  return n
}
const icon = (name) => {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
  for (const [k, v] of Object.entries({
    viewBox: '0 0 24 24',
    fill: 'none',
    stroke: 'currentColor',
    'stroke-width': 1.65,
    'stroke-linecap': 'round',
    'stroke-linejoin': 'round',
    'aria-hidden': true,
  }))
    svg.setAttribute(k, v)
  for (const [tag, attrs] of shapes[name] || shapes.Globe) {
    const part = document.createElementNS(svg.namespaceURI, tag)
    for (const [k, v] of Object.entries(attrs)) part.setAttribute(k, v)
    svg.append(part)
  }
  return svg
}
function btn(shape, title, fn, label = false) {
  const n = el('button', label ? '' : 'icon')
  n.title = title
  n.type = 'button'
  n.setAttribute('aria-label', title)
  if (shape) n.append(icon(shape))
  if (label) n.append(title)
  n.onclick = fn
  return n
}
const action = (shape, title, fn) => btn(shape, title, fn, true)
const row = (...nodes) => {
  const n = el('div', 'row')
  n.append(...nodes)
  return n
}
const text = (s) => el('p', '', s)
const heading = (s) => el('h3', '', s)
function field(title, value = '', type = 'text') {
  const label = el('label', '', title),
    i = el(type === 'area' ? 'textarea' : 'input')
  if (type !== 'area') i.type = type
  i.value = value
  label.append(i)
  return [label, i]
}
function select(title, items, value, fn) {
  const label = el('label', '', title),
    s = el('select')
  for (const name of items) s.add(new Option(name, name))
  s.value = value
  s.onchange = () => fn(s.value)
  label.append(s)
  return label
}
let timer
function toast(s) {
  const n = $('#toast')
  n.hidden = false
  n.textContent = s
  clearTimeout(timer)
  timer = setTimeout(() => (n.hidden = true), 3200)
}
async function send(name, data) {
  const r = await cirrio.send(name, data)
  if (r.error) {
    toast(r.error)
    return
  }
  return r.value
}
const cfg = JSON.parse(localStorage.getItem('cirrio-1') || 'null') || {
  spaces: [
    { name: 'Личное', grid: defaults() },
    {
      name: 'Работа',
      grid: defaults()
        .slice(0, 2)
        .concat([{ type: 'note', x: 3, y: 6, w: 6, h: 3, note: '' }]),
    },
  ],
  index: 0,
  theme: 'Жемчуг',
  glass: 29,
  engine: 'DuckDuckGo',
  bookmarks: [],
}
const save = () => localStorage.setItem('cirrio-1', JSON.stringify(cfg))
const space = () => cfg.spaces[cfg.index]
const grid = () => space().grid
const themes = {
  Жемчуг: 'opacity(1)',
  Иней: 'saturate(2.8) hue-rotate(-12deg)',
  Лаванда: 'saturate(2.8) hue-rotate(52deg)',
  Персик: 'saturate(3) hue-rotate(152deg)',
  Мята: 'saturate(2.6) hue-rotate(-62deg)',
}
function paint() {
  document.body.style.setProperty('--hue', themes[cfg.theme])
  document.body.style.setProperty('--alpha', cfg.glass / 100)
  document.body.classList.toggle('dark', !!cfg.dark)
}
paint()
let state = {},
  tab = {},
  editing = false,
  historyStack = [],
  future = [],
  panelKey = '',
  tabKey = '',
  boardKey = ''
const panel = (name) => send('panel', name === state.panel ? '' : name)
function go(value) {
  if (value.trim() && !editing) send('go', { value, engine: cfg.engine })
}
function modal(title, nodes, submit, onSave) {
  const d = $('dialog'),
    f = el('form', 'stack')
  const ok = action('Check', submit, null)
  ok.type = 'submit'
  ok.className = 'primary'
  f.append(
    el('h2', '', title),
    ...nodes,
    row(
      action(null, 'Отмена', () => d.close()),
      ok,
    ),
  )
  f.onsubmit = (e) => {
    e.preventDefault()
    if (onSave() !== false) d.close()
  }
  d.replaceChildren(f)
  d.showModal()
}
function nameSpace(add) {
  const [l, i] = field('Название', add ? '' : space().name)
  i.required = true
  i.maxLength = 20
  modal(add ? 'Новое пространство' : 'Пространство', [l], 'Сохранить', () => {
    if (!i.value.trim()) return false
    if (add) {
      cfg.index = cfg.spaces.length
      cfg.spaces.push({
        grid: structuredClone(cfg.spaces[0].grid).map((m) =>
          m.type === 'note' ? { ...m, note: '' } : m,
        ),
      })
    }
    space().name = i.value.trim()
    resetEdit()
    draw()
  })
}
function resetEdit() {
  editing = false
  historyStack = []
  future = []
}
function snapshot() {
  historyStack.push(structuredClone(grid()))
  if (historyStack.length > 40) historyStack.shift()
  future = []
}
function restore(from, to) {
  if (!from.length) return
  to.push(grid())
  space().grid = from.pop()
  draw()
}
function insert(item) {
  const slot = vacant(grid(), item)
  if (!slot) return false
  snapshot()
  grid().push(slot)
  draw()
  return true
}
function linkDialog(index = -1) {
  const m = grid()[index]
  const [a, name] = field('Подпись', m?.type === 'link' ? m.label : '')
  const [b, url] = field('Адрес сайта', m?.url || '')
  name.maxLength = 32
  url.required = true
  url.placeholder = 'example.com'
  const error = text('')
  modal('Быстрая ссылка', [a, b, error], 'Готово', () => {
    let u
    try {
      u = new URL(
        url.value.includes('://') ? url.value : 'https://' + url.value,
      )
      if (!['http:', 'https:'].includes(u.protocol) || u.username || u.password)
        throw Error()
    } catch {
      error.textContent = 'Укажи адрес сайта без логина и пароля'
      return false
    }
    const data = {
      type: 'link',
      label: name.value.trim() || u.hostname,
      url: u.href,
    }
    if (m) {
      snapshot()
      Object.assign(m, data)
      if (!grid().some((x) => x.type === 'add')) {
        const add = vacant(grid(), {
          type: 'add',
          label: 'Добавить',
          w: 1,
          h: 2,
        })
        if (add) grid().push(add)
      }
      draw()
    } else if (!insert({ ...data, w: 1, h: 2 })) {
      error.textContent = 'Освободи две ячейки по вертикали'
      return false
    }
  })
}
const types = {
  clock: ['Clock3', 'Часы', 4, 2],
  search: ['Search', 'Поиск', 5, 1],
  link: ['Link2', 'Ссылка', 1, 2],
  note: ['NotebookPen', 'Заметка', 3, 3],
  ai: ['Sparkles', 'Ассистент'],
  settings: ['Settings', 'Настройки'],
  privacy: ['Shield', 'Приватность'],
  marks: ['Bookmark', 'Закладки'],
  timer: ['Timer', 'Таймер', 2, 2],
  media: ['AudioLines', 'Медиа'],
  add: ['Plus', 'Добавить'],
}
function catalog() {
  const error = text('')
  modal(
    'Модули',
    [
      row(
        ...Object.entries(types).map(([type, [shape, title, w = 1, h = 2]]) =>
          action(shape, title, () => {
            if (type === 'link') {
              $('dialog').close()
              linkDialog()
              return
            }
            if (insert({ type, w, h })) $('dialog').close()
            else error.textContent = 'Нет свободной области ' + w + ' × ' + h
          }),
        ),
      ),
      error,
    ],
    'Закрыть',
    () => {},
  )
}
const brands = {
  'youtube.com':
    '<rect x="1" y="4.3" width="22" height="15.4" rx="4.8" fill="#ff0033"/><path fill="white" d="M10 8l6 4-6 4z"/>',
  'web.telegram.org':
    '<circle cx="12" cy="12" r="11" fill="#28a8e9"/><path fill="white" d="M5 11.6l13-5.1q1-.3.8 1l-2.1 10q-.2 1-1.3.4l-5-3.7 5-4.8q.4-.5-.3-.2l-6.3 4-3.8-1q-1-.3 0-.6"/>',
  'figma.com':
    '<path fill="#f45330" d="M12 1H8.4a3.7 3.7 0 0 0 0 7.4H12z"/><path fill="#ff8b89" d="M12 1h3.6a3.7 3.7 0 0 1 0 7.4H12z"/><path fill="#9c5aff" d="M12 8.4H8.4a3.7 3.7 0 0 0 0 7.4H12z"/><path fill="#0ac995" d="M12 15.8H8.4a3.7 3.7 0 1 0 3.6 3.7z"/><circle fill="#19baff" cx="15.7" cy="12.1" r="3.7"/>',
  'github.com':
    '<path fill="currentColor" d="M12 1a11 11 0 0 0-3.5 21.4v-2.7c-3 .7-3.7-1.3-3.7-1.3-.6-1.5-1.6-1.9-1.6-1.9 1.8-.5 2.7 1.3 2.7 1.3 1 1.4 2.6.9 2.9.6.1-.7.4-1.2.8-1.5C4 16.3 3.4 10.7 6.1 8c-.3-1-.3-2 .1-3.1 1.4-.2 3.3 1.3 3.3 1.3 1.6-.4 3.4-.4 5 0 0 0 1.9-1.5 3.3-1.3.4 1.1.4 2.1.1 3.1 2.7 2.7 2.1 8.3-3.5 8.9.8.6 1.1 1.5 1.1 2.5v3A11 11 0 0 0 12 1"/>',
  'music.yandex.ru':
    '<circle cx="12" cy="12" r="11" fill="#ffd52e"/><path stroke="#181819" stroke-width="2.1" d="M12 3v18M3 12h18M6 6l12 12M6 18L18 6M9 5l6 14M5 15l14-6"/>',
  'mail.google.com':
    '<path stroke-width="3.8" stroke="#4086f4" d="M3 20V6"/><path stroke-width="3.8" stroke="#32a852" d="M21 20V6"/><path stroke="#e74335" stroke-width="3.8" stroke-linejoin="round" d="M1.9 5L12 12.6 22.1 5"/>',
}
function brand(url) {
  const host = new URL(url.includes('://') ? url : 'https://' + url).hostname
  if (!Object.hasOwn(brands, host))
    return icon(host === 'chatgpt.com' ? 'Aperture' : 'Globe')
  const s = icon('Globe')
  s.setAttribute('stroke', 'none')
  s.innerHTML = brands[host]
  return s
}
function moduleUI(m, i) {
  const n = el('div', 'module')
  function place(p) {
    n.style.gridArea =
      p.y + 1 + ' / ' + (p.x + 1) + ' / span ' + p.h + ' / span ' + p.w
  }
  place(m)
  if (m.type === 'clock') n.append(el('div', 'clock'))
  else if (m.type === 'search') {
    const f = el('form', 'glass search'),
      input = el('input')
    input.placeholder = 'Поиск или адрес сайта'
    input.autocomplete = 'off'
    input.spellcheck = false
    const submit = btn('ArrowRight', 'Перейти', null)
    submit.type = 'submit'
    submit.classList.add('submit')
    f.append(
      icon('Search'),
      input,
      btn('Sparkles', 'Спросить ИИ', () => {
        draft = input.value
        panel('ai')
      }),
      submit,
    )
    f.onsubmit = (e) => {
      e.preventDefault()
      go(input.value)
    }
    n.append(f)
  } else if (m.type === 'note') {
    const w = el('div', 'glass widget'),
      area = el('textarea')
    area.value = m.note || ''
    area.placeholder = 'Запиши мысль…'
    area.maxLength = 5000
    area.oninput = () => {
      m.note = area.value
      save()
    }
    w.append(el('b', '', 'Заметка'), area)
    n.append(w)
  } else {
    const [shape, title] = types[m.type],
      b = el('button', 'shortcut')
    b.title = m.url || title
    const tile = el('span', 'glass tile')
    tile.append(m.url ? brand(m.url) : icon(shape))
    const caption = el('span', 'caption', m.label || title)
    if (m.type === 'timer') caption.dataset.timer = i
    b.append(tile, caption)
    b.onclick = () => {
      if (m.type === 'link') go(m.url)
      else if (m.type === 'add') linkDialog(i)
      else if (m.type === 'timer') {
        m.until = m.until > Date.now() ? 0 : Date.now() + 1500000
        save()
        tick()
      } else panel(m.type)
    }
    n.append(b)
  }
  if (editing) {
    for (const control of n.querySelectorAll('input,button,textarea'))
      control.disabled = true
    const tools = el('div', 'handles')
    if (m.type === 'link')
      tools.append(btn('Pencil', 'Изменить', () => linkDialog(i)))
    tools.append(
      btn('X', 'Удалить', () => {
        snapshot()
        grid().splice(i, 1)
        draw()
      }),
    )
    const resize = btn('Maximize2', 'Изменить размер', null)
    resize.className = 'resize'
    n.append(tools, resize)
    n.onpointerdown = (e) => {
      if (tools.contains(e.target) || e.button !== 0) return
      e.preventDefault()
      n.setPointerCapture(e.pointerId)
      const scale = resize.contains(e.target),
        board = $('#board'),
        gap = parseFloat(getComputedStyle(board).gap)
      let next = m
      n.classList.add('moving')
      n.onpointermove = (p) => {
        const dx = Math.round(
            ((p.clientX - e.clientX) * 12) / (board.clientWidth + gap),
          ),
          dy = Math.round(
            ((p.clientY - e.clientY) * 10) / (board.clientHeight + gap),
          )
        next = scale
          ? {
              ...m,
              w: Math.min(
                12 - m.x,
                Math.max(m.type === 'search' ? 4 : 1, m.w + dx),
              ),
              h: Math.min(10 - m.y, Math.max(1, m.h + dy)),
            }
          : {
              ...m,
              x: Math.min(12 - m.w, Math.max(0, m.x + dx)),
              y: Math.min(10 - m.h, Math.max(0, m.y + dy)),
            }
        place(next)
        n.classList.toggle('bad', !fits(grid(), next, i))
      }
      n.onpointercancel = draw
      n.onpointerup = () => {
        if (next !== m && fits(grid(), next, i)) {
          snapshot()
          Object.assign(m, next)
        }
        draw()
      }
    }
  }
  return n
}
function tick() {
  const now = new Date()
  for (const n of document.querySelectorAll('.clock')) {
    const time = now.toLocaleTimeString('ru', {
      hour: '2-digit',
      minute: '2-digit',
    })
    if (n.dataset.time !== time) {
      n.dataset.time = time
      const date = now.toLocaleDateString('ru', {
        weekday: 'long',
        day: 'numeric',
        month: 'long',
      })
      n.replaceChildren(
        time,
        el('small', '', date[0].toUpperCase() + date.slice(1)),
      )
    }
  }
  for (const n of document.querySelectorAll('[data-timer]')) {
    const m = grid()[n.dataset.timer],
      s = Math.ceil((m.until - Date.now()) / 1000)
    n.textContent =
      s > 0
        ? Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0')
        : '25 минут'
    if (m.until && s <= 0) {
      m.until = 0
      save()
      toast('Время вышло')
    }
  }
}
setInterval(tick, 1000)
function draw() {
  save()
  const b = $('#board')
  b.replaceChildren()
  b.classList.toggle('edit', editing)
  if (editing)
    for (let i = 0; i < 120; i++) {
      const c = el('div', 'gridcell')
      c.style.gridArea = 1 + Math.floor(i / 12) + ' / ' + (1 + (i % 12))
      b.append(c)
    }
  b.append(...grid().map(moduleUI))
  tick()
  const spaces = $('#spaces')
  spaces.replaceChildren(
    ...cfg.spaces.map(({ name }, i) => {
      const a = action(i ? 'Layers3' : 'House', name, () => {
        if (cfg.index === i) nameSpace(false)
        else {
          cfg.index = i
          resetEdit()
          draw()
        }
      })
      if (cfg.index === i) a.classList.add('chosen')
      return a
    }),
    btn('Plus', 'Новое пространство', () => nameSpace(true)),
  )
  $('#custom').replaceChildren(
    btn(cfg.dark ? 'Sun' : 'Moon', 'Сменить тему', () => {
      cfg.dark = !cfg.dark
      paint()
      draw()
    }),
    btn('Palette', 'Оформление', () => panel('settings')),
    action(
      editing ? 'Check' : 'LayoutGrid',
      editing ? 'Готово' : 'Настроить',
      () => {
        editing = !editing
        if (state.panel) panel('')
        draw()
      },
    ),
  )
  $('#editTools').hidden = !editing
  $('#editTools').replaceChildren(
    btn('Undo2', 'Отменить', () => restore(historyStack, future)),
    btn('Redo2', 'Повторить', () => restore(future, historyStack)),
    action('Plus', 'Модуль', catalog),
    btn('RotateCw', 'Сбросить сетку', () =>
      modal(
        'Вернуть исходную сетку?',
        [text('Заменит модули текущего пространства, включая заметки.')],
        'Сбросить',
        () => {
          snapshot()
          space().grid = defaults()
          draw()
        },
      ),
    ),
  )
}

let draft = ''
function bookmark() {
  if (!tab.url || tab.tor || tab.error) return
  const i = cfg.bookmarks.findIndex((x) => x.url === tab.url)
  if (i >= 0) cfg.bookmarks.splice(i, 1)
  else cfg.bookmarks.unshift({ title: tab.title, url: tab.url })
  save()
  panelKey = ''
  render({ ...state, focus: '' })
  toast(i < 0 ? 'Закладка добавлена' : 'Закладка удалена')
}
function settings(n) {
  const [l, range] = field('Плотность стекла', cfg.glass, 'range')
  range.min = 8
  range.max = 85
  range.oninput = () => {
    cfg.glass = +range.value
    paint()
    save()
  }
  n.append(
    heading('Оформление'),
    select('Палитра', Object.keys(themes), cfg.theme, (v) => {
      cfg.theme = v
      save()
      paint()
    }),
    l,
    select('Поиск', ['DuckDuckGo', 'Google', 'Яндекс'], cfg.engine, (v) => {
      cfg.engine = v
      save()
    }),
    heading('Память'),
    text(
      'Выгружает фоновые сайты без звука. При возврате они откроются заново. Несохранённые данные могут потеряться.',
    ),
    action('Moon', 'Выгрузить фоновые вкладки', async () => {
      const count = await send('sleep')
      if (count !== undefined) toast('Выгружено вкладок — ' + count)
    }),
    heading('Сервисы'),
    text(
      'Ключи хранятся на этом компьютере с защитой Windows. Запросы оплачиваются по тарифам сервисов.',
    ),
  )
  for (const [name, title] of [
    ['openai', 'OpenAI · ИИ и перевод'],
    ['audd', 'AudD · музыка'],
  ]) {
    const [label, input] = field(title, '', 'password')
    input.autocomplete = 'off'
    input.placeholder = state.keys[name] ? 'Ключ сохранён' : 'Вставь API-ключ'
    const line = row(
      input,
      btn('Check', 'Сохранить', () => {
        if (input.value.trim()) send('save', { name, value: input.value })
      }),
    )
    if (state.keys[name])
      line.append(
        btn('Trash2', 'Удалить ключ', () => send('save', { name, value: '' })),
      )
    label.append(line)
    n.append(label)
  }
  const status = text(state.update)
  status.id = 'update'
  const apply = action('Download', 'Установить и закрыть Cirrio', () =>
    send('install'),
  )
  apply.hidden = !state.ready
  apply.id = 'install'
  n.append(
    heading('Cirrio ' + state.version),
    status,
    action('RefreshCw', 'Проверить обновления', () => send('check')),
    apply,
  )
}
function assistant(n) {
  if (tab.tor) {
    n.append(text('В прокси-вкладке ассистент отключён.'))
    return
  }
  const [l, context] = field('Фрагмент страницы · до 6 000 знаков', '', 'area')
  context.rows = 6
  context.maxLength = 6000
  context.placeholder =
    'Выдели текст на странице и нажми «Взять текст». Без выделения возьму начало статьи.'
  const [q, input] = field('Твой вопрос', draft, 'area')
  draft = ''
  input.maxLength = 2000
  input.placeholder = 'Например, сравни аргументы автора'
  const out = el('div', 'field result')
  const get = action('ScanText', 'Взять текст', async () => {
    context.value = (await send('extract')) || ''
  })
  const copy = action('Copy', 'Копировать', async () => {
    await navigator.clipboard.writeText(
      [input.value, context.value].filter(Boolean).join('\n\n'),
    )
    toast('Скопировано')
  })
  const ask = action('Sparkles', 'Отправить в OpenAI', async () => {
    if (!input.value.trim()) {
      input.focus()
      return
    }
    ask.disabled = true
    out.textContent = 'Готовлю ответ…'
    out.textContent =
      (await send('ask', { question: input.value, context: context.value })) ||
      ''
    ask.disabled = false
  })
  ask.className = 'primary'
  const compact = action('FileText', 'Сократить на устройстве', () => {
    if (!context.value.trim()) {
      toast('Сначала возьми текст страницы')
      return
    }
    context.value = shorten(context.value, input.value)
    toast('Осталось знаков — ' + context.value.length)
  })
  n.append(
    text(
      'Проверь фрагмент перед отправкой или скопируй его для чата. Сокращение выбирает предложения по ключевым словам без обращения к сети.',
    ),
    l,
    row(get, copy),
    compact,
    q,
    row(
      ...['Сделай выжимку', 'Переведи на русский'].map((s) =>
        action(null, s, () => (input.value = s)),
      ),
    ),
    ask,
    out,
  )
}
function media(n) {
  if (tab.tor) {
    n.append(text('В прокси-вкладках отправка звука отключена.'))
    return
  }
  const result = el('div', 'field result')
  const capture = (name, shape, label) => {
    const b = action(shape, label, async () => {
      b.disabled = true
      result.textContent = 'Слушаю 10 секунд…'
      result.textContent = (await send(name)) || ''
      b.disabled = false
    })
    return b
  }
  n.append(
    text(
      'Запусти видео или песню. По нажатию Cirrio передаст следующие 10 секунд звука плеера выбранному сервису. Микрофон не используется.',
    ),
    heading('Распознавание музыки'),
    capture('music', 'AudioLines', 'Узнать трек через AudD'),
    heading('Перевод видео'),
    capture('translate', 'Languages', 'Перевести речь через OpenAI'),
    result,
    text(
      'Перевод появится здесь текстом. Для встроенных фреймов и защищённого контента захват может быть недоступен.',
    ),
    action('KeyRound', 'Ключи сервисов', () => panel('settings')),
  )
}
function privacy(n) {
  n.append(
    heading(tab.tor ? 'SOCKS5 · 127.0.0.1:' + tab.tor : 'Обычное соединение'),
    text(
      'Подключись через уже запущенный локальный Tor или другой SOCKS5. Каждая прокси-вкладка получает отдельное временное хранилище.',
    ),
    action('Shield', 'Новая вкладка · порт 9050', () => send('tor', 9050)),
    action('Shield', 'Новая вкладка · порт 9150', () => send('tor', 9150)),
    text(
      'Без работающего прокси сайты не откроются. Cirrio не проверяет, куда ведёт прокси, и не скрывает отпечаток браузера. Обновления идут отдельно. Это не замена Tor Browser или системному VPN.',
    ),
    action('Globe', 'Новая обычная вкладка', () => send('plain')),
  )
}
function marks(n) {
  if (!cfg.bookmarks.length)
    n.append(text('Нажми звезду рядом с адресом сайта или Ctrl+D.'))
  for (const m of cfg.bookmarks) {
    const b = action('Bookmark', m.title.slice(0, 27), () => go(m.url))
    b.title = m.url
    n.append(
      row(
        b,
        btn('Trash2', 'Удалить', () => {
          cfg.bookmarks.splice(cfg.bookmarks.indexOf(m), 1)
          save()
          panelKey = ''
          render(state)
        }),
      ),
    )
  }
}
const panels = { settings, ai: assistant, media, privacy, marks }
function render(s) {
  state = s
  tab = s.tabs.find((x) => x.id === s.active)
  const web = !!tab.url
  const key = JSON.stringify([
    s.active,
    s.tabs.map(({ title, id, tor, sound, sleeping }) => [
      title,
      id,
      tor,
      sound,
      sleeping,
    ]),
  ])
  if (tabKey !== key) {
    tabKey = key
    const nav = $('#tabs')
    nav.replaceChildren(
      ...s.tabs.map((t) => {
        const a = el('div', 'tab' + (t === tab ? ' active' : ''))
        a.title = t.title
        a.append(
          icon(
            t.tor
              ? 'Shield'
              : t.sleeping
                ? 'Moon'
                : t.sound
                  ? 'Volume2'
                  : t.url
                    ? 'Globe'
                    : 'Grid2x2',
          ),
          el('span', '', t.title),
          btn('X', 'Закрыть вкладку', (e) => {
            e.stopPropagation()
            send('close', t.id)
          }),
        )
        a.onclick = () => send('select', t.id)
        a.onauxclick = (e) => {
          if (e.button === 1) send('close', t.id)
        }
        return a
      }),
      btn('Plus', 'Новая вкладка · Ctrl+T', () => send('new')),
    )
    nav.querySelector('.active')?.scrollIntoView({ inline: 'nearest' })
  }
  $('#bar').hidden = !web
  $('main').style.setProperty('--side', s.panel ? '366px' : '0px')
  $('aside').style.setProperty('--top', web ? '112px' : '74px')
  $('#board').hidden = web
  $('footer').hidden = web
  if (boardKey !== s.active + ':' + web) {
    boardKey = s.active + ':' + web
    resetEdit()
    if (!web) draw()
    $('#address').value = tab.url
  }
  if (web) {
    const back = btn('ArrowLeft', 'Назад', () => send('back')),
      forward = btn('ArrowRight', 'Вперёд', () => send('forward'))
    back.disabled = !tab.back
    forward.disabled = !tab.forward
    $('#nav').replaceChildren(
      back,
      forward,
      btn(
        tab.loading ? 'X' : 'RotateCw',
        tab.loading ? 'Остановить' : 'Обновить',
        () => send('reload'),
      ),
      btn('House', 'На стартовую', () => send('home')),
    )
    if (document.activeElement !== $('#address')) $('#address').value = tab.url
    $('#url span').replaceChildren(
      icon(
        tab.tor
          ? 'Shield'
          : tab.url.startsWith('https:') && !tab.error
            ? 'Lock'
            : 'ShieldAlert',
      ),
      tab.tor ? 'SOCKS' : '',
    )
    const mark = btn('Star', 'Закладка · Ctrl+D', bookmark)
    if (cfg.bookmarks.some((x) => x.url === tab.url))
      mark.firstChild.style.fill = 'currentColor'
    mark.disabled = !!tab.tor
    $('#barEnd').replaceChildren(mark)
  }
  const error = $('#error')
  error.hidden = !tab.error
  if (tab.error)
    error.replaceChildren(
      el('h2', '', 'Страница недоступна'),
      text(tab.error),
      text(
        tab.tor
          ? 'Проверь локальный SOCKS5 на порту ' +
              tab.tor +
              '. Прямое подключение отключено.'
          : '',
      ),
      action('RefreshCw', 'Повторить', () => send('reload')),
    )
  const next = [s.active, s.panel, s.keys.openai, s.keys.audd].join(':')
  if (panelKey !== next) {
    panelKey = next
    const aside = $('aside')
    aside.hidden = !s.panel
    $('#tools').replaceChildren(
      ...['media', 'ai', 'marks', 'privacy', 'settings'].map((name) => {
        const [shape, title] = types[name]
        const b = btn(shape, title, () => panel(name))
        if (name === s.panel || (name === 'privacy' && tab.tor))
          b.classList.add('chosen')
        return b
      }),
    )
    aside.replaceChildren()
    if (s.panel) {
      const top = row(
        el('h2', '', types[s.panel][1]),
        btn('X', 'Закрыть', () => panel('')),
      )
      top.classList.add('between')
      const body = el('div', 'stack')
      aside.append(top, body)
      panels[s.panel](body)
    }
  }
  if ($('#update')) {
    $('#update').textContent = s.update
    $('#install').hidden = !s.ready
  }
  if (s.focus === 'bookmark') bookmark()
  if (s.focus === 'address' || s.focus === 'search') {
    const input = $(web ? '#address' : '.search input')
    if (input) {
      input.focus()
      input.select()
    } else if (!web && s.focus === 'search') {
      const [l, i] = field('Поиск или адрес сайта')
      modal('Перейти', [l], 'Открыть', () => {
        resetEdit()
        go(i.value)
      })
    }
  }
}
$('#tabs').onwheel = (e) => ($('#tabs').scrollLeft += e.deltaY)
$('#brand').onclick = () => send('new')
$('#system').append(
  ...[
    ['Minus', 'Свернуть', 'min'],
    ['Square', 'Развернуть', 'max'],
    ['X', 'Закрыть', 'quit'],
  ].map(([shape, name, cmd]) => {
    const b = btn(shape, name, () => send(cmd))
    b.classList.add('glass')
    return b
  }),
)
$('#url').onsubmit = (e) => {
  e.preventDefault()
  const url = $('#address').value
  $('#address').blur()
  go(url)
}
$('#address').onkeydown = (e) => {
  if (e.key === 'Escape') $('#address').value = tab.url
}
$('#address').onfocus = (e) => e.target.select()
$('#address').onblur = () => {
  $('#address').value = tab.url
}
document.onkeydown = (e) => {
  if (e.key === 'Escape' && editing && !$('dialog').open) {
    editing = false
    draw()
  }
  if (editing && e.ctrlKey && e.code === 'KeyZ') {
    e.preventDefault()
    restore(historyStack, future)
  }
}
cirrio.listen(render)

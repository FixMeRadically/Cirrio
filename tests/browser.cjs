const assert = require('node:assert/strict')
const http = require('node:http')
const path = require('node:path')
const fs = require('node:fs')
const home = 'chrome-extension://doidfhhojjfphbjglecbgonpmcajgeob/'
const local = path.resolve(process.env.CIRRIO_TEST_ROOT || '.local')
const server = http.createServer((req, res) => {
  res.setHeader('content-type', 'text/html; charset=utf-8')
  res.setHeader('Content-Security-Policy', "default-src 'none'; base-uri 'none'; form-action 'none'")
  if (req.url === '/one') return res.end('<title>Page /one</title><a href="/two">Next</a>')
  if (req.url === '/two') return res.end('<title>Page /two</title><a href="/two">Next</a>')
  res.writeHead(404)
  res.end('Not found')
})
async function run() {
  const puppeteer = await import('puppeteer-core')
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const url = 'http://127.0.0.1:' + server.address().port
  const paths = ['ui', 'shazam', 'vot'].map((s) => path.join(local, s))
  fs.mkdirSync('.local', { recursive: true })
  const browser = await puppeteer.launch({
    executablePath: path.join(local, 'engine', 'chrome.exe'),
    headless: true,
    pipe: true,
    timeout: 20000,
    userDataDir: fs.mkdtempSync(path.resolve('.local', 'test-run-')),
    ignoreDefaultArgs: true,
    args: [
      '--headless=new',
      '--remote-debugging-pipe',
      '--no-default-browser-check',
      '--no-first-run',
      '--disable-background-networking',
      '--load-extension=' + paths.join(','),
      'about:blank',
    ],
  })
  try {
    const page = await browser.newPage()
    await page.setViewport({ width: 1360, height: 800 })
    page.setDefaultTimeout(11000)
    page.on('pageerror', (err) => console.error(err.message))
    await page.goto(home + 'index.html')
    console.log(
      await page.title(),
      await page.evaluate(() => document.body.innerText.slice(0, 100)),
    )
    await page.waitForSelector('dialog[open]')
    await page.screenshot({ path: '.local/welcome.png' })
    await page.click('dialog .primary')
    if (process.env.CIRRIO_TEST_NATIVE) {
      const result = await page.evaluate(() => native('status'))
      assert.equal(result.version, require('../package.json').version)
      console.log('Native Messaging OK')
      await page.evaluate(() =>
        chrome.runtime.sendMessage({ cmd: 'tor', mode: 'obfs4', bridge: '' }),
      )
      await page.waitForFunction(
        async () => {
          const { tor } = await chrome.storage.session.get('tor')
          return tor?.error || tor?.progress >= 1
        },
        { timeout: 20000 },
      )
      const state = await page.evaluate(() => chrome.storage.session.get('tor'))
      console.log(state)
      assert.ok(state.tor.progress >= 1)
      await page.evaluate(() => chrome.runtime.sendMessage({ cmd: 'stop' }))
    }
    await page.screenshot({ path: '.local/new-home.png' })
    assert.equal(await page.$$eval('.module', (nodes) => nodes.length), 10)
    assert.equal(
      await page.evaluate(() => resolve('пример.рф', 'Google')),
      'https://xn--e1afmkfd.xn--p1ai/',
    )
    await page.click('#custom button:last-child')
    await page.screenshot({ path: '.local/new-edit.png' })
    await page.evaluate(() => insert({ type: 'note', w: 3, h: 3 }))
    assert.equal(await page.$$eval('.module', (nodes) => nodes.length), 11)
    await page.click('#editTools button')
    await page.click('#custom button:last-child')
    await page.type('.search input', url + '/one')
    await Promise.all([page.waitForNavigation(), page.click('.submit')])
    assert.equal(page.url(), url + '/one')
    await Promise.all([page.waitForNavigation(), page.click('a')])
    await page.goBack()
    assert.equal(page.url(), url + '/one')
    await page.goForward()
    await page.reload()
    assert.equal(page.url(), url + '/two')
    console.log('History + address + reload OK')
    await page.goto('chrome://newtab/')
    console.log(await page.title(), page.url())
    await page.waitForSelector('.search')
    await page.evaluate(() => render('privacy'))
    assert.equal(await page.$eval('aside h3', (n) => n.textContent), 'Сеть Tor')
    await page.goto('chrome://extensions')
    const exts = await page.evaluate(
      () =>
        new Promise((r) =>
          chrome.developerPrivate.getExtensionsInfo({}, (list) =>
            r(list.map((x) => [x.name, x.state, x.id])),
          ),
        ),
    )
    console.log(
      exts.filter((x) =>
        [
          'mmioliijnhnoblpgimnlajmefafdfilb',
          'lhcjcppagcbccdfahjleanbanmjeedag',
          'doidfhhojjfphbjglecbgonpmcajgeob',
        ].includes(x[2]),
      ),
    )
    for (const id of [
      'mmioliijnhnoblpgimnlajmefafdfilb',
      'lhcjcppagcbccdfahjleanbanmjeedag',
    ])
      assert.ok(exts.some((x) => x[2] === id && x[1] === 'ENABLED'))
    await page.goto(home + 'popup.html')
    await page.waitForSelector('aside textarea')
    await page.evaluate(() => importData())
    await browser.waitForTarget(
      (t) => t.url().includes('settings/importData'),
      { timeout: 8000 },
    )
    console.log('Cirrio, extensions and import OK')
    const boot = await browser.newPage()
    const key = 'Cirrio' + '1'.repeat(24)
    await boot.goto(home + 'launch.html?test=1&key=' + key)
    console.log('boot', await boot.title())
    const ctrl = await (
      await browser.waitForTarget(
        (t) =>
          t.url().includes('index.html?') && t.url().includes('key=' + key),
        { timeout: 8000 },
      )
    ).page()
    ctrl.setDefaultTimeout(7500)
    ctrl.on('pageerror', (err) => console.error('Frame error', err))
    await ctrl.setViewport({ width: 1400, height: 840 })
    await new Promise((resolve) => setTimeout(resolve, 400))
    console.log(
      await ctrl.evaluate(() => [
        document.title,
        document.body.innerText.slice(0, 200),
      ]),
    )
    await ctrl.waitForSelector('.frame .tab.active')
    await ctrl.screenshot({ path: '.local/toolbar.png' })
    await ctrl.click('#address')
    await ctrl.keyboard.type(url + '/one')
    await ctrl.keyboard.press('Enter')
    await boot.waitForSelector('a', { timeout: 6000 })
    await boot.click('a')
    await ctrl.waitForFunction(() =>
      document.querySelector('#address').value.endsWith('/two'),
    )
    await ctrl.click('#nav button:first-child')
    await ctrl.waitForFunction(() =>
      document.querySelector('#address').value.endsWith('/one'),
    )
    await ctrl.click('#nav button:nth-child(2)')
    await ctrl.waitForFunction(() =>
      document.querySelector('#address').value.endsWith('/two'),
    )
    await ctrl.click('#barEnd button[title^="Закладка"]')
    await ctrl.waitForFunction(
      () =>
        document.querySelector('#barEnd button[title^="Закладка"] svg').style
          .fill === 'currentcolor',
    )
    await ctrl.click('[data-panel="menu"]')
    await ctrl.waitForSelector('aside .entry')
    await ctrl.screenshot({ path: '.local/menu.png' })
    await ctrl.click('.newButtons button')
    await ctrl.waitForFunction(
      () =>
        document.querySelector('.tab.active span').textContent ===
        'Новая вкладка',
    )
    await ctrl.click('.tab.active button')
    await ctrl.waitForFunction(() =>
      document.querySelector('#address').value.endsWith('/two'),
    )
    console.log(
      'Frame, navigation, bookmarks, menu, tab creation and closing OK',
    )
  } finally {
    await browser.close()
  }
}
run()
  .catch((e) => {
    console.error(e)
    process.exitCode = 1
  })
  .finally(() => server.close())

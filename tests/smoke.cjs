const { app } = require('electron')
const fs = require('node:fs')
const assert = require('node:assert/strict')
const delay = (ms) => new Promise((r) => setTimeout(r, ms))
module.exports = async ({ win, command, selected, tabs }) => {
  const ui = win.webContents
  const js = (code) => ui.executeJavaScript(code)
  const shot = async (name) => {
    await delay(400)
    fs.writeFileSync(
      '.local/' + name + '.png',
      (await ui.capturePage()).toPNG(),
    )
  }
  const server = require('node:http').createServer((req, res) => {
    res.setHeader('content-type', 'text/html')
    res.end('<title>Cirrio test</title><article>Local article</article>')
  })
  const log = (...a) => console.log(...a)
  ui.on('console-message', (e) => log(e.message))
  try {
    await delay(500)
    await shot('home')
    assert.equal(await js("document.querySelectorAll('.module').length"), 10)
    await js("document.querySelector('#custom button:last-child').click()")
    await shot('edit')
    await js("insert({type:'note',w:3,h:3})")
    assert.equal(await js('grid().length'), 11)
    await js("document.querySelector('#editTools button').click()")
    assert.equal(await js('grid().length'), 10)
    await js("document.querySelector('#custom button:last-child').click()")
    const png = await js(
      '(' +
        function () {
          const canvas = document.createElement('canvas'),
            ctx = canvas.getContext('2d')
          canvas.width = canvas.height = 256
          const g = ctx.createLinearGradient(0, 0, 190, 256)
          g.addColorStop(0, '#ffffff')
          g.addColorStop(1, '#aebaca')
          ctx.fillStyle = g
          ctx.beginPath()
          ctx.roundRect(2, 2, 252, 252, 70)
          ctx.fill()
          ctx.fillStyle = '#192330'
          ctx.translate(30, 30)
          ctx.scale(5.45, 5.45)
          for (const path of document.querySelectorAll('#brand path'))
            ctx.fill(new Path2D(path.getAttribute('d')))
          return canvas.toDataURL()
        }.toString() +
        ')()',
    )
    fs.writeFileSync('ui/icon.png', Buffer.from(png.split(',')[1], 'base64'))
    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
    const local = 'http://127.0.0.1:' + server.address().port
    await js(
      "document.querySelector('.search input').value=" +
        JSON.stringify(local) +
        ";document.querySelector('.search').requestSubmit()",
    )
    await delay(900)
    const wc = selected().view.webContents
    assert.equal(await command('extract'), 'Local article')
    await js(
      "document.querySelector('#address').focus();document.querySelector('#address').value=" +
        JSON.stringify(local + '/page2') +
        ";document.querySelector('#url').requestSubmit()",
    )
    await delay(500)
    assert.equal(selected().url, local + '/page2')
    assert.equal(
      await wc.executeJavaScript('typeof require+":"+typeof cirrio'),
      'undefined:undefined',
    )
    await command('panel', 'ai')
    await delay(300)
    assert.equal(
      await js("document.querySelector('aside h2').textContent"),
      'Ассистент',
    )
    await js("document.querySelector('aside .stack button').click()")
    await delay(350)
    assert.equal(
      await js("document.querySelector('aside textarea').value"),
      'Local article',
    )
    await command('panel', 'settings')
    await delay(300)
    assert.equal(
      await js(
        "document.querySelectorAll('aside input[type=password]').length",
      ),
      2,
    )
    await command('new')
    assert.equal(tabs.length, 2)
    const closed = new Promise((resolve) => wc.once('destroyed', resolve))
    assert.equal(await command('sleep'), 1)
    await Promise.race([closed, delay(3000)])
    assert.equal(wc.isDestroyed(), true)
    await command('close')
    await delay(600)
    assert.equal(await command('extract'), 'Local article')
    assert.ok(selected().view.webContents.navigationHistory.canGoBack())
    await command('bookmark')
    await delay(250)
    assert.equal(await js('cfg.bookmarks.length'), 1)
    await command('bookmark')
    await delay(300)
    await command('tor', 9050)
    await command('go', { value: local })
    await delay(800)
    log('proxy', selected().error)
    await assert.rejects(command('extract'), /SOCKS/)
    assert.match(
      await selected().view.webContents.session.resolveProxy(local),
      /^SOCKS5 /,
    )
    await command('close')
    if (process.env.CIRRIO_LIVE) {
      await command('go', { value: 'https://example.com' })
      await delay(3500)
      log('live', selected().error, selected().title)
      assert.equal(selected().title, 'Example Domain')
      assert.ok((await command('extract')).length > 30)
    }
    await command('home')
    log('SMOKE PASS')
    app.exit(0)
  } catch (e) {
    console.error(e)
    app.exit(1)
  }
}

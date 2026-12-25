const fs = require('node:fs')
const path = require('node:path')
async function make() {
  const { launch } = await import('puppeteer-core')
  const browser = await launch({
    executablePath: path.resolve('.local/engine/chrome.exe'),
    headless: true,
    pipe: true,
    args: ['--disable-background-networking'],
  })
  try {
    const page = await browser.newPage()
    const logo = fs
      .readFileSync('ui/index.html', 'utf8')
      .match(/<svg[\s\S]+?<\/svg\s*>/)[0]
      .replaceAll('currentColor', '#162138')
      .replace(
        '<svg',
        '<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"',
      )
    for (const [name, w, h] of [
      ['panel', 656, 1256],
      ['banner', 600, 228],
    ]) {
      const bmp = await page.evaluate(
        async ({ w, h, logo }) => {
          const canvas = document.createElement('canvas'),
            g = canvas.getContext('2d')
          canvas.width = w
          canvas.height = h
          const image = new Image()
          image.src = 'data:image/svg+xml;base64,' + btoa(logo)
          await image.decode()
          const gradient = g.createLinearGradient(0, 0, w, h)
          gradient.addColorStop(0, '#fbfdff')
          gradient.addColorStop(0.58, '#cad4e5')
          gradient.addColorStop(1, '#8894b0')
          g.fillStyle = gradient
          g.fillRect(0, 0, w, h)
          function sphere(x, y, r) {
            const sphere = g.createRadialGradient(
              x - 0.32 * r,
              y - 0.32 * r,
              0,
              x,
              y,
              r,
            )
            ;['#ffffff', '#e2edfa', '#bbc6db', '#8c9bbb', '#f8fbff'].forEach(
              (v, i) => sphere.addColorStop([0, 0.56, 0.81, 0.97, 1][i], v),
            )
            g.fillStyle = sphere
            g.shadowColor = '#172b552b'
            g.shadowBlur = 42
            g.shadowOffsetY = 28
            g.beginPath()
            g.arc(x, y, r, 0, Math.PI * 2)
            g.fill()
            g.shadowBlur = 0
            g.shadowOffsetY = 0
          }
          const tall = h > w
          if (tall) {
            sphere(385, 870, 442)
            sphere(-100, 1310, 399)
            sphere(561, 532, 83)
          } else {
            sphere(540, 249, 258)
          }
          g.fillStyle = '#ffffff41'
          g.beginPath()
          g.moveTo(-50, 25)
          g.lineTo(w + 10, h * 0.89)
          g.lineTo(w + 5, h * 1.24)
          g.lineTo(-40, 420)
          g.fill()
          g.fillStyle = '#162138'
          g.textAlign = 'center'
          const x = tall ? 328 : 246,
            y = tall ? 180 : 114
          g.drawImage(image, x - 175, y - 50, 100, 100)
          g.font = '600 94px Segoe UI'
          g.fillText('Cirrio', x + 61, y + 31)
          if (tall) {
            g.font = '34px Segoe UI'
            g.fillStyle = '#4b5872'
            g.fillText('Браузер для Windows', 328, 302)
          }
          const array = new Uint8Array(54 + w * h * 3),
            d = new DataView(array.buffer)
          array.set([66, 77])
          for (const [i, n] of [
            [2, array.length],
            [10, 54],
            [14, 40],
            [18, w],
            [22, h],
            [26, 1],
            [28, 24],
            [34, w * h * 3],
          ])
            d.setUint32(i, n, true)
          const px = g.getImageData(0, 0, w, h).data
          for (let y = 0; y < h; y++)
            for (let x = 0; x < w; x++) {
              const i = 4 * (y * w + x),
                o = 54 + 3 * ((h - y - 1) * w + x)
              array[o] = px[i + 2]
              array[o + 1] = px[i + 1]
              array[o + 2] = px[i]
            }
          let s = ''
          for (let i = 0; i < array.length; i += 16000)
            s += String.fromCharCode(...array.subarray(i, i + 16000))
          return [btoa(s), canvas.toDataURL().split(',')[1]]
        },
        { logo, w, h },
      )
      fs.writeFileSync(
        'scripts/' + name + '.bmp',
        Buffer.from(bmp[0], 'base64'),
      )
      fs.writeFileSync('.local/' + name + '.png', Buffer.from(bmp[1], 'base64'))
    }
  } finally {
    await browser.close()
  }
}
make()

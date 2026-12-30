const fs = require('node:fs')
const path = require('node:path')
async function make() {
  const { launch } = await import('puppeteer-core')
  const browser = await launch({
    executablePath: process.env.CIRRIO_TEST_CHROME || path.resolve('.local/engine/chrome.exe'),
    headless: true,
    pipe: true,
    args: ['--disable-background-networking'],
  })
  try {
    const page = await browser.newPage()
    const logo = fs.readFileSync('engine/native/mark.svg', 'utf8')
    const sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
    const header = Buffer.alloc(6 + sizes.length * 16)
    header.writeUInt16LE(1, 2)
    header.writeUInt16LE(sizes.length, 4)
    const images = [header]
    let offset = header.length
    for (const [index, size] of sizes.entries()) {
      const png = Buffer.from(await page.evaluate(async (logo, size) => {
        const image = new Image()
        image.src = 'data:image/svg+xml;base64,' + btoa(logo)
        await image.decode()
        const canvas = document.createElement('canvas')
        canvas.width = canvas.height = size
        canvas.getContext('2d').drawImage(image, 0, 0, size, size)
        return canvas.toDataURL().split(',')[1]
      }, logo, size), 'base64')
      const at = 6 + index * 16
      header[at] = header[at + 1] = size % 256
      header.writeUInt16LE(1, at + 4)
      header.writeUInt16LE(32, at + 6)
      header.writeUInt32LE(png.length, at + 8)
      header.writeUInt32LE(offset, at + 12)
      offset += png.length
      images.push(png)
    }
    fs.writeFileSync('engine/native/cirrio.ico', Buffer.concat(images))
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
          gradient.addColorStop(0.58, '#cedfe6')
          gradient.addColorStop(1, '#a8abc4')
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
            sphere(457, 914, 498)
            sphere(-95, 1240, 382)
            sphere(71, 493, 81)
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
            g.font = '600 32px Segoe UI'
            g.fillStyle = '#415069'
            g.fillText('N A T I V E    /    0 . 4', 328, 295)
            // A miniature glass module grid, using the same palette as Home.
            g.save()
            g.translate(328, 771)
            g.rotate(-0.19)
            for (const [x,y,width,height] of [
              [-231,-231,260,260], [56,-231,175,145],
              [56,-59,175,290], [-231,56,260,175],
            ]) {
              const tile=g.createLinearGradient(x,y,x+width,y+height)
              tile.addColorStop(0,'#ffffffea')
              tile.addColorStop(1,'#ffffff3e')
              g.shadowColor='#18284a33'
              g.shadowBlur=32
              g.shadowOffsetY=16
              g.beginPath()
              g.roundRect(x,y,width,height,49)
              g.fillStyle=tile
              g.fill()
              g.shadowColor='transparent'
              g.lineWidth=3
              g.strokeStyle='#ffffffcf'
              g.stroke()
            }
            g.drawImage(image,-174,-174,146,146)
            g.restore()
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

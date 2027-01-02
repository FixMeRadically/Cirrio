// Loopback-only test site. Record what the visible document actually rendered.
const http = require('node:http')
const fs = require('node:fs')
const path = require('node:path')
const root = process.argv[2]
let number = 0
const pfx = path.join(root, 'loopback.pfx')
if (fs.existsSync(pfx)) {
  const authn = fs.existsSync(path.join(root,'loopback.der')) && require('./native-authn.cjs')(root)
  const tls = require('node:https').createServer({pfx:fs.readFileSync(pfx), passphrase:'fixture'}, (req, res) => {
    if (authn) return authn(req,res)
    fs.writeFileSync(path.join(root, 'unexpected-request'), 'TLS accepted')
    res.end('unexpected')
  })
  tls.on('connection', () => fs.appendFileSync(path.join(root, 'tls-connections'), '1'))
  tls.listen(0, '127.0.0.1', () =>
    fs.writeFileSync(path.join(root, 'tls-port'), String(tls.address().port)))
}
const server = http.createServer((req, res) => {
  const url = new URL(req.url, 'http://localhost')
  res.setHeader('Cache-Control', 'no-store')
  const timing = url.pathname.match(/^\/(measure|paint)\/((?:web|home)-\d+)$/)
  if (timing) {
    const [,phase,id]=timing
    fs.writeFileSync(path.join(root,(phase==='paint'?'paint-':'request-')+id),
      (url.searchParams.get('ms')||'').replace(/[^0-9,]/g,'').slice(0,40))
    if (phase==='paint') return res.end()
    res.setHeader('Content-Type','text/html')
    return res.end(`<title>${id}</title><body>Cirrio ${id}<script>
      const start=Math.round(performance.now())
      const frames=new Promise(resolve=>requestAnimationFrame(()=>{
        const raf=Math.round(performance.now())
        requestAnimationFrame(()=>resolve([start,raf,Math.round(performance.now())]))
      }))
      const paint=new Promise(resolve=>new PerformanceObserver(list=>{
        const fcp=list.getEntries().find(e=>e.name==='first-contentful-paint')
        if(fcp) resolve(Math.round(fcp.startTime))
      }).observe({type:'paint',buffered:true}))
      Promise.all([frames,paint]).then(([times,fcp])=>fetch('/paint/${id}?ms='+[...times,fcp]))
    </script>`)
  }
  if (url.pathname === '/cache-probe') {
    const countPath = path.join(root, 'cache-count')
    const count = fs.existsSync(countPath) ? Number(fs.readFileSync(countPath, 'utf8')) || 0 : 0
    fs.writeFileSync(countPath, String(count + 1))
    res.setHeader('Cache-Control', 'public, max-age=600')
    res.setHeader('No-Vary-Search', 'params=("ignored")')
    res.setHeader('ETag', '"cirrio-cache-v1"')
    res.setHeader('Content-Type', 'text/html; charset=utf-8')
    return res.end('<title>Cirrio cache probe</title><body>cache-body-47fa1b76</body>')
  }
  if (url.pathname === '/blob-payload') {
    // Exceeds Chromium's 5 MiB streaming-blob memory threshold on Windows.
    res.setHeader('Content-Type','application/octet-stream')
    return res.end(Buffer.alloc(8*1024*1024, 0x43))
  }
  if (url.pathname === '/blob-test') {
    res.setHeader('Content-Type','text/html; charset=utf-8')
    return res.end(`<title>Loading blob</title><script>
      (async()=>{
        const blob = window.keepAlive = await (await fetch('/blob-payload')).blob()
        const last = new Uint8Array(await blob.slice(-1).arrayBuffer())
        document.title = blob.size === 8388608 && last[0] === 67 ? 'Blob ready' : 'Blob mismatch'
      })().catch(()=>{document.title='Blob failed'})
    </script>`)
  }
  if (url.pathname === '/compat') {
    const ua = req.headers['user-agent'] || ''
    const lang = req.headers['accept-language'] || ''
    const valid = ua.includes('Chrome/') && lang.startsWith('ru')
    res.setHeader('Content-Type','text/html; charset=utf-8')
    return res.end(`<!doctype html><title>${valid?'Compatible':'Bad headers'}</title>
      <a target="_blank" rel="noopener" href="/two">New tab fixture</a>`)
  }
  if (url.pathname === '/tab-icon.svg') {
    fs.writeFileSync(path.join(root,'tab-icon'),req.headers.cookie || 'anonymous')
    res.setHeader('Content-Type','image/svg+xml')
    return res.end('<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="32" height="32" fill="#ec1566"/></svg>')
  }
  if (url.pathname === '/cookie-set') {
    res.setHeader('Set-Cookie', [
      'cirrio_probe=opaque_marker_94bf727f; HttpOnly; SameSite=Strict; Path=/; Max-Age=1800',
      'temporary_probe=temporary; HttpOnly; SameSite=Strict; Path=/'
    ])
    return res.end('<title>Stored</title>')
  }
  if (url.pathname === '/cookie-read') {
    const cookie = req.headers.cookie || ''
    return res.end('<title>' + (cookie === 'cirrio_probe=opaque_marker_94bf727f' ?
      'Restored' : cookie ? 'Unexpected' : 'Empty') + '</title>')
  }
  if (url.pathname === '/auth-deny') {
    return res.end(`<!doctype html><title>Pending</title><script>
      navigator.credentials.get({publicKey:{challenge:crypto.getRandomValues(new Uint8Array(32)),
        timeout:30000}}).then(()=>document.title='Unexpected', e=>document.title=e.name)
    </script>`)
  }
  if (url.pathname === '/native-access') {
    res.setHeader('Content-Type','text/html')
    return res.end(`<!doctype html><title>Checking</title><script>
      navigator.permissions.query({name:'geolocation'}).then(p=>{
        window.geoStatus=p
        const report=()=>document.title=p.state
        p.onchange=report
        report()
        setInterval(async ()=>{
          const current=(await navigator.permissions.query({name:'geolocation'})).state
          if(current!==p.state || document.title!==current) {
            document.title=current+'-'+p.state
          }
        },350)
      })
    </script>`)
  }
  if (url.pathname === '/native-permissions') {
    res.setHeader('Content-Type','text/html')
    return res.end(`<!doctype html><title>Checking</title><script>
      (async () => {
        const states = await Promise.all(['geolocation','notifications','camera','microphone']
          .map(async name => (await navigator.permissions.query({name})).state))
        const geo = await new Promise(resolve => navigator.geolocation.getCurrentPosition(
          () => resolve(false), error => resolve(error.code === 1), {timeout:3000}))
        document.title = states.every(state => state === 'denied') && geo ? 'Denied' : 'Unexpected'
      })().catch(() => document.title = 'Error')
    </script>`)
  }
  if (url.pathname === '/gpu') {
    res.setHeader('Content-Type','text/html')
    res.setHeader('Content-Security-Policy',"default-src 'none'; script-src 'unsafe-inline'")
    return res.end(`<!doctype html><title>Rendering</title><canvas width="16" height="16"></canvas>
      <script>
        const mode=location.search==='?low'?'low-power':'high-performance'
        const gl=document.querySelector('canvas').getContext('webgl2',{powerPreference:mode})
        if(!gl)document.title='NoWebGL'
        else {
          const ext=gl.getExtension('WEBGL_debug_renderer_info')
          const gpu=ext?gl.getParameter(ext.UNMASKED_RENDERER_WEBGL):''
          const family=/swiftshader|basic render|llvmpipe/i.test(gpu)?'software':
            /NVIDIA/i.test(gpu)?'NVIDIA':/Radeon|AMD/i.test(gpu)?'AMD':/Intel/i.test(gpu)?'Intel':'unknown'
          let n=0
          const pixel=new Uint8Array(4)
          function frame(){
            const red=n%2
            gl.clearColor(red,1-red,0,1)
            gl.clear(gl.COLOR_BUFFER_BIT)
            gl.readPixels(8,8,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel)
            if(gl.isContextLost()||gl.getError()!==gl.NO_ERROR||pixel[0]!==255*red||
               pixel[1]!==255*(1-red)||pixel[2]!==0||pixel[3]!==255){
              document.title='PixelMismatch'
            } else if(++n<60) requestAnimationFrame(frame)
            else document.title='Drawn-'+family
          }
          requestAnimationFrame(frame)
        }
      </script>`)
  }
  if (url.pathname === '/broken') return req.socket.destroy()
  if (url.pathname === '/cut' || url.pathname === '/oversize') {
    const huge = url.pathname === '/oversize'
    res.writeHead(200, {
      'Content-Disposition':'attachment; filename="'+(huge?'huge':'cut')+'.txt"',
      'Content-Length':huge ? 8000000000000000 : 8000000,
      'Content-Type':'text/plain',
    })
    res.write(Buffer.alloc(32768,65))
    const timer=setTimeout(()=>res.destroy(),500)
    res.on('close',()=>clearTimeout(timer))
    return
  }
  if (url.pathname === '/storage') {
    res.setHeader('Content-Type','text/html')
    return res.end(`<body style="background:#365892"><script>
      document.title=document.cookie.includes('cirrio=test')||localStorage.getItem('test')?'Stored':'Clean'
      if(location.search){document.cookie='cirrio=test; Max-Age=3600; SameSite=Lax';localStorage.setItem('test','1')}
    </script>`)
  }
  if (url.pathname === '/clip') {
    res.setHeader('Content-Type','video/webm')
    return res.end(fs.readFileSync(path.join(root,'clip.webm')))
  }
  if (url.pathname === '/mdn') {
    res.setHeader('Content-Type','text/html')
    return res.end(`<title>Player</title><video src="https://interactive-examples.mdn.mozilla.net/media/cc0-videos/flower.webm"
      muted autoplay ontimeupdate="if(this.currentTime>1 && this.videoWidth>0)document.title='Played'"></video>`)
  }
  if (url.pathname === '/video') {
    res.setHeader('Content-Type','text/html')
    return res.end('<title>Player</title><video src="/clip" muted autoplay ontimeupdate="if(this.currentTime>0.35)document.title=\'Decoded\'"></video>')
  }
  if (url.pathname === '/slow') {
    const chunk=Buffer.alloc(32768,65)
    let count=80
    res.writeHead(200,{'Content-Disposition':'attachment; filename="slow.txt"','Content-Length':count*chunk.length,'Content-Type':'text/plain'})
    const timer=setInterval(()=>{
      res.write(chunk)
      if(--count===0){clearInterval(timer);res.end()}
    },125)
    res.on('close',()=>clearInterval(timer))
    return
  }
  if (url.pathname === '/archive') {
    res.setHeader('Content-Disposition', 'attachment; filename="test.zip"')
    res.setHeader('Content-Type', 'application/zip')
    return res.end('Cirrio test, no executable content')
  }
  if (url.pathname === '/file') {
    res.setHeader('Content-Disposition', 'attachment; filename="cirrio.txt"')
    res.setHeader('Content-Type', 'text/plain')
    return res.end('Cirrio download check')
  }
  if (url.pathname === '/redirect') {
    res.writeHead(302, {Location: '/two'})
    return res.end()
  }
  if (url.pathname === '/status') {
    fs.appendFileSync(path.join(root, 'events'), url.searchParams.get('state') + '\n')
    return res.end()
  }
  if (url.pathname === '/action') {
    const file = path.join(root, 'action')
    if (!fs.existsSync(file)) return res.end()
    const action = fs.readFileSync(file, 'utf8').trim()
    fs.unlinkSync(file)
    return res.end(action)
  }
  const title = {'/one':'First', '/two':'Second', '/three':'Third', '/four':'Fourth'}[url.pathname]
  if (!title) { res.writeHead(404); return res.end() }
  res.setHeader('Content-Type', 'text/html; charset=utf-8')
  res.end(`<!doctype html><link rel="icon" href="/tab-icon.svg"><style>body{background:#668ab6}</style><title>${title}</title><h1>${title}</h1>
    <a href="/redirect" style="position:fixed;left:0;top:0;width:120px;height:60px;">Next</a> <input aria-label="Draft">
    <a href="/archive" download style="position:fixed;left:0;top:80px;width:120px;height:60px;">Archive</a>
    <script>
      const field = document.querySelector('input'), id = ${++number}
      function report() {
        if (!document.hidden)
          fetch('/status?state=' + encodeURIComponent([location.pathname, id, field.value].join('|')))
      }
      document.addEventListener('click', e => { if (!e.target.closest('a')) report() })
      window.onpageshow = document.onvisibilitychange = report
      window.onpopstate = () => {
        document.title = location.pathname === '/two' ? 'Second' : 'Third'
        report()
      }
      document.querySelector('a').onclick = e => {
        if (location.pathname !== '/two') return
        e.preventDefault()
        history.pushState({}, '', '/three')
        document.title = 'Third'
        report()
      }
      setInterval(async () => {
        if (document.hidden) return
        const action = await (await fetch('/action')).text()
        if (action === 'slow') location.href='/slow'
         if (action === 'cut' || action === 'oversize') location.href='/'+action
        if (action === 'download') location.href='/file?private=omitted'
        if (action === 'rename') document.title = 'Updated'
        if (action === 'edit') {field.value = 'draft'; report()}

      }, 120)
    </script>`)
})
server.listen(0, '127.0.0.1', () =>
  fs.writeFileSync(path.join(root, 'port'), String(server.address().port)))

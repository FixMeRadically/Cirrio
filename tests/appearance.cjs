// Exercise the exact bundled templates with an isolated, in-memory profile.
const fs=require('node:fs')
const path=require('node:path')
const assert=require('node:assert/strict')
const read=file=>fs.readFileSync(path.join(__dirname,'../src/core_host',file),'utf8')
function template(kind){
 let text=read(kind==='home'?'home.html':'panel.html')
 for(const [key,file] of Object.entries({studioHTML:'appearance.html',studioJS:'appearance.js',catalog:'visual.json',studioCSS:'appearance.css',boardCSS:'board.css',popup:'popup.js',boardJS:'board.js',wall:'wall.css',brands:'brands.html'}))
  text=text.replaceAll('@'+key,()=>read(file))
 return text.replaceAll('@kind',kind).replaceAll('@title','Cirrio')
}
async function run(){
 const {launch}=await import('puppeteer-core')
 const browser=await launch({executablePath:process.env.CIRRIO_TEST_CHROME||'C:/Program Files/Google/Chrome/Application/chrome.exe',headless:true,pipe:true,args:['--disable-background-networking']})
 try{
  const page=await browser.newPage(),errors=[]
  page.on('pageerror',e=>errors.push(String(e)))
  const open=async(kind,width,height)=>{
   await page.goto('about:blank')
   await page.setViewport({width,height})
   await page.setContent(template(kind))
   assert.equal(await page.evaluate(()=>getComputedStyle(document.body).display),'none')
   await page.evaluate(kind=>{
    const settings={visual:{},motion:true,backdrop:'pearl',dark_mode:false}
    const items=kind==='downloads'?[]:undefined
    const data={dark:false,...settings,settings,items,permissions:[],logins:[],board:[],engine:'DuckDuckGo',size:68,columns:8,links:['youtube.com','web.telegram.org','github.com','chatgpt.com','figma.com','music.yandex.ru','mail.google.com'].map((host,i)=>({url:'https://'+host,title:['YouTube','Telegram','GitHub','ChatGPT','Figma','Музыка','Почта'][i]}))}
    window.cirrioAction=action=>{
     const index=action.indexOf(':')
     const key=action.slice(0,index)
     if(key==='visual'||key==='board')data[key]=settings[key]=JSON.parse(action.slice(index+1))
     if(key==='studio'){
      const {visual,board}=JSON.parse(action.slice(index+1))
      data.visual=settings.visual=visual
      data.board=board
     }
     window.syncCirrio(data)
    }
    window.syncCirrio(data)
   },kind)
   assert.notEqual(await page.evaluate(()=>getComputedStyle(document.body).display),'none')
  }
  await open('home',1360,780)
  const sizes=[44,56,68,84,100]
  for(const size of sizes){
   const actual=await page.evaluate(size=>{
    document.documentElement.style.setProperty('--size',size+'px')
    return document.querySelector('#tiles .tile i').offsetWidth
   },size)
   assert.equal(actual,size)
  }
  await page.evaluate(()=>document.documentElement.style.setProperty('--size','68px'))
  await page.evaluate(()=>syncAppearance({welcome:true,motion:true,visual:{}}))
  assert.ok(await page.$('#salute'))
  await page.keyboard.press('Escape')
  assert.equal(await page.$('#salute'),null)
  await page.evaluate(()=>{
   for(const choices of Object.values(visualCatalog))if(Object.keys(choices).length<10)throw Error('Missing styles')
   for(const theme of visualThemes)for(const [k,v] of Object.entries(presetTokens(theme)))if(!visualCatalog[k][v])throw Error(k+':'+v)
  })
  const shot=async label=>{
   if(!process.env.CIRRIO_SCREENSHOTS)return
   await page.evaluate(()=>Promise.all(document.getAnimations().filter(a=>isFinite(a.effect.getComputedTiming().endTime)).map(a=>a.finished.catch(()=>{}))))
   await page.screenshot({path:'dist/visual-'+label+'.png'})
  }
  await page.click('#visual')
  assert.equal(await page.$eval('#appearance',d=>d.matches(':modal')),false)
  await page.click('#search input')
  assert.ok(await page.$('#search input:focus'))
  assert.ok(await page.$('#appearance[open]'))
  assert.equal(await page.$$eval('#styles select',nodes=>nodes.length),0)
  for(const key of ['background','buttons','shapes','tabs','motion','accent','border','type','icons','popup','mainmenu','tabmenu','confirm']){
   await page.click('#visualForm [data-field="'+key+'"]')
   assert.ok(await page.$$eval('#styleOptions button',nodes=>nodes.length)>=10)
   if(key==='background')await shot('gallery')
   await page.click(key==='background'?'#styleOptions [data-value=aurora]':'#styleOptions button:first-child')
  }
  await page.type('#visualName','Миша')
  await page.click('#themes button:nth-child(2)')
  await shot('editor')
  await page.click('#visualForm .primary')
  await page.waitForFunction(()=>document.querySelector('#greeting').textContent.endsWith('Миша'))
  await shot('home')
  await page.click('#visual')
  await page.click('#themes button:nth-child(3)')
  await page.click('#backgroundStyles button')
  await page.click('#styleOptions [data-value=plain]')
  await page.keyboard.press('Escape')
  await page.waitForFunction(()=>document.documentElement.dataset.vBackground==='aurora')
  await page.click('#visual')
  await page.evaluate(()=>{
   for(const [id,value] of [['visualAccent','#123456'],['visualBackground','#172839']]){
    const input=document.getElementById(id)
    input.value=value
    input.dispatchEvent(new Event('input'))
   }
  })
  await page.click('#visualForm .primary')
  assert.deepEqual(await page.evaluate(()=>[currentVisual.accentCustom,currentVisual.backgroundCustom,
   getComputedStyle(document.querySelector('.wall')).backgroundColor]),['#123456','#172839','rgb(23, 40, 57)'])
  await page.click('#visual')
  await page.click('#themes button:nth-child(4)')
  await page.click('#visualForm .primary')
  assert.ok(await page.evaluate(()=>!currentVisual.accentCustom&&currentVisual.backgroundCustom==='#172839'))
  await page.click('#visual')
  await page.click('#visualReset')
  await page.click('#visualForm .primary')
  assert.ok(await page.evaluate(()=>!('accentCustom' in currentVisual)&&!('backgroundCustom' in currentVisual)))
  for(let i=0;i<10;i++){
   await page.click('#visual')
   if(i===0)await page.type('#visualName','Миша')
   await page.click('#themes button:nth-child('+(i+1)+')')
   await page.click('#visualForm .primary')
   assert.equal(await page.evaluate(i=>Object.entries(presetTokens(visualThemes[i])).every(([key,v])=>currentVisual[key]===v)&&currentVisual.name==='Миша',i),true)
   await page.evaluate(i=>document.documentElement.classList.toggle('dark',i===4||i===9),i)
   if([0,2,4,9].includes(i))await shot('theme'+i)
  }
  await page.click('#visual')
  await page.click('#chooseClock')
  assert.equal(await page.$$eval('#clockFaces button',buttons=>buttons.length),10)
  await shot('clocks')
  await page.click('[data-face=dial]')
  await page.click('#design')
  await page.click('#look')
  await page.click('[data-face=split]')
  await page.click('#editStyle')
  await page.click('#design')
  assert.equal(await page.$eval('.block .clock',c=>c.dataset.clock),'split')
  await page.click('#discard')
  assert.equal(await page.evaluate(()=>currentVisual.clock),'stack')
  assert.equal(await page.evaluate(()=>saved.length),0)
  await page.emulateMediaFeatures([{name:'prefers-reduced-motion',value:'reduce'}])
  await page.evaluate(()=>syncAppearance({welcome:true,motion:true,visual:currentVisual}))
  assert.equal(await page.$('#salute'),null)
  assert.equal(await page.evaluate(()=>document.getAnimations().length),0)
  await page.click('#visual')
  await page.click('#chooseClock')
  await page.click('[data-face=serif]')
  await page.click('#design')
  await page.click('#look')
  await page.click('[data-face=split]')
  await page.click('#apply')
  assert.equal(await page.evaluate(()=>saved[0].style),'split')
  assert.equal(await page.evaluate(()=>currentVisual.clock),'serif')
  await page.click('#visual')
  await page.click('#design')
  await page.click('#layout')
  assert.equal(await page.$$eval('.layoutPreview',els=>els.length),10)
  await page.evaluate(()=>{
   for(const name of Object.keys(layoutNames)){
    const grid=new Set()
    for(const {x,y,w,h} of layoutBlocks(name)){
     if(x<0||y<0||x+w>24||y+h>24)throw Error('Bounds '+name)
     for(let i=x;i<x+w;i++)for(let j=y;j<y+h;j++){
      const index=i+j*24
      if(grid.has(index))throw Error('Overlap '+name)
      grid.add(index)
     }
    }
   }
  })
  assert.ok(await page.$$eval('.layoutPreview',els=>els.every(el=>el.clientWidth>=96)))
  await shot('layouts')
  await page.click('#styleOptions [data-value=work]')
  await page.click('#undo')
  await page.click('#redo')
  await page.click('#apply')
  assert.equal(await page.evaluate(()=>document.querySelectorAll('.block').length),6)
  await page.click('#visual')
  await page.click('#design')
  for(const [width,height] of [[1360,780],[860,500],[620,390]]){
   await page.setViewport({width,height})
   assert.ok(await page.evaluate(()=>board.getBoundingClientRect().bottom<=studio.getBoundingClientRect().top+1&&studio.getBoundingClientRect().bottom<=innerHeight+1))
   if(width===1360)await shot('grid')
  }
  await page.click('#discard')
  await page.setViewport({width:1360,height:780})
  await page.click('#visual')
  await page.click('#design')
  await page.click('#layout')
  await page.click('#styleOptions [data-value=clear]')
  for(const kind of ['progressDay','progressWeek','progressMonth','progressQuarter','progressYear','utc']){
   await page.click('#insert')
   await page.click('#styleOptions [data-value='+kind+']')
   await page.click('#look')
   await page.click('#styleOptions [data-value=leaf]')
  }
  await page.click('#apply')
  assert.equal(await page.$$eval('.block[data-v-shapes=leaf]',els=>els.length),6)
  assert.equal(await page.$$eval('.block progress',els=>els.length),5)
  assert.match(await page.$eval('.utc',el=>el.textContent),/UTC$/)
  await open('settings',1120,750)
  assert.deepEqual(await page.$$eval('#size option',options=>options.map(o=>o.value)),sizes.map(n=>'size'+n))
  assert.equal(await page.$$eval('#settings select:not([hidden])',els=>els.length),1)
  await page.click('#visual')
  for(const [field,id] of [['mainmenu','bubble'],['tabmenu','compact'],['confirm','plain']]){
   await page.click('#styles [data-field='+field+']')
   await page.click('#styleOptions [data-value='+id+']')
  }
  await page.click('#visualForm .primary')
  assert.deepEqual(await page.evaluate(()=>[currentVisual.mainmenu,currentVisual.tabmenu,currentVisual.confirm]),['bubble','compact','plain'])
  await page.click('[data-action=import-browser-profile]')
  assert.equal(await page.$eval('dialog.cirrio-confirm[open]',e=>getComputedStyle(e).borderRadius),'2px')
  await page.keyboard.press('Escape')
  await page.click('[data-action=import-passwords]')
  assert.ok(await page.$('dialog.cirrio-confirm[open]'))
  await page.keyboard.press('Escape')
  await page.click('#visual')
  await page.click('#themes button:nth-child(5)')
  await page.click('#visualForm .primary')
  assert.equal(await page.evaluate(()=>document.documentElement.dataset.vClock),'dial')
  await open('downloads',960,640)
  // Hold back the native response for two paint cycles: no default layout
  // may become visible, including on reactivation after a settings change.
  await page.emulateMediaFeatures([{name:'prefers-color-scheme',value:'dark'}])
  await page.goto('about:blank')
  await page.setContent(template('home').replace('</script>',()=>
   `window.chrome={send:()=>{}};\n${read('../../engine/native/bridge.js')}</script>`))
  const frame=()=>page.evaluate(async()=>{
   await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))
   return [getComputedStyle(document.documentElement).backgroundColor,
    getComputedStyle(document.body).display,document.documentElement.dataset.vBackground??null]
  })
  const sync=background=>page.evaluate(background=>receiveCirrio(JSON.stringify({
   dark:true,visual:{background},links:[],board:[],motion:false,size:68,engine:'DuckDuckGo'
  })),background)
  assert.deepEqual(await frame(),['rgb(30, 30, 31)','none',null])
  await sync('charcoal')
  assert.deepEqual((await frame()).slice(1),['block','charcoal'])
  await page.evaluate(()=>invalidateCirrio())
  assert.equal((await frame())[1],'none')
  await sync('aurora')
  assert.deepEqual((await frame()).slice(1),['block','aurora'])
  assert.deepEqual(errors,[])
  console.log('10 themes, visual galleries, UTC, progress widgets, import consent, save/cancel, reduced motion, undo/redo, responsive grid and panels passed')
 }finally{await browser.close()}
}
run().catch(e=>{console.error(e);process.exitCode=1})

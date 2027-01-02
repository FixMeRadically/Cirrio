// The same fixed catalog drives the form and the Rust allowlist.
const visualCatalog = @catalog
const visualThemes = [
 ['Жемчуг','pearl','glass','round','card','gentle','slate','silk','system','light','brand','soft'],
 ['Север','aurora','frost','pill','glass','float','ocean','halo','light','accent','coin','round'],
 ['Бумага','paper','outline','soft','segmented','drift','clay','hair','book','serif','stamp','panel'],
 ['Графит','mono','minimal','square','rail','snap','slate','ink','mono','mono','mono','plain'],
 ['Орбита','orbit','glow','blob','dots','orbit','violet','inset','wide','dial','disc','bubble'],
 ['Закат','sunset','gradient','leaf','floating','wave','rose','none','round','split','shadow','arc'],
 ['Роща','forest','soft','notch','stack','spring','moss','dot','human','bold','letter','edge'],
 ['Схема','mesh','contrast','cut','underline','pulse','cobalt','double','heavy','digital','ink','line'],
 ['Дымка','mist','ghost','diamond','minimal','none','plum','dash','classic','outline','bare','compact'],
 ['Призма','neon','neon','hex','wide','shimmer','amber','bold','narrow','stack','accent','capsule']
]
const visualFields = {background:'Фон',buttons:'Кнопки',shapes:'Форма',tabs:'Вкладки',motion:'Движение',accent:'Цветовая гамма',border:'Обводка',type:'Шрифт',clock:'Часы',icons:'Значки',popup:'Меню и окна'}
const popupFields={mainmenu:'Главное меню',tabmenu:'Меню вкладок',confirm:'Подтверждения'}
const allFields={...visualFields,...popupFields}
function presetTokens(theme) {
 return Object.fromEntries(Object.keys(visualFields).slice(1).map((field,i)=>[field,theme[i+2]]))
}
function salutation(now,name) {
 const h=now.getHours()
 return (h<5?'Доброй ночи':h<12?'Доброе утро':h<18?'Добрый день':'Добрый вечер')+(name?', '+name:'')
}
function renderTime(el,now,style){
 const hours=now.toLocaleTimeString('ru',{hour:'2-digit',minute:'2-digit',second:style==='mono'?'2-digit':undefined})
 el.dataset.clock=style
 const readable=node('span',hours)
 readable.className='spoken-time'
 if(style==='dial'){
  el.replaceChildren(readable)
  el.style.setProperty('--hour',(now.getHours()*30+now.getMinutes()/2)+'deg')
  el.style.setProperty('--minute',now.getMinutes()*6+'deg')
 }else if(['split','accent','stack'].includes(style)){
  el.replaceChildren(...hours.split(':').map(value=>{
   const part=node('span',value)
   part.setAttribute('aria-hidden','true')
   return part
  }),readable)
 }else el.textContent=hours
}
const appearance=$('#appearance')
function clockSample(host,style,now){
 const face=node('span','')
 face.className='clock'
 face.setAttribute('aria-hidden','true')
 renderTime(face,now,style)
 host.replaceChildren(face)
}
let galleryTick
function chooseClock(style,apply){
 const gallery=$('#clockGallery'),now=new Date()
 $('#clockFaces').replaceChildren(...Object.entries(visualCatalog.clock).map(([id,label])=>{
  const btn=node('button',''),sample=node('span','')
  sample.className='sample'
  btn.setAttribute('aria-pressed',id===style)
  btn.dataset.face=id
  btn.append(sample,node('span',label))
  clockSample(sample,id,now)
  btn.onclick=()=>{gallery.close();if(id!==style)apply(id)}
  return btn
 }))
 $('#closeGallery').onclick=()=>gallery.close()
 closeGalleries()
 gallery.show()
 $('#clockFaces [aria-pressed=true]').focus()
 clearInterval(galleryTick)
 let galleryMinute=now.getMinutes()
 galleryTick=setInterval(()=>{
  if(document.hidden)return
  const now=new Date()
  for(const face of gallery.querySelectorAll('.clock')){
   if(face.dataset.clock==='mono'||now.getMinutes()!==galleryMinute)
    renderTime(face,now,face.dataset.clock)
  }
  galleryMinute=now.getMinutes()
 },1000)
 gallery.onclose=()=>{if(!gallery.open)clearInterval(galleryTick)}
}
let currentVisual={},displayVisual={},baseBg='pearl'
function previewVisual(v){
 displayVisual=v
 const root=document.documentElement
 for(const field of Object.keys(visualFields)){
  const attr='v'+field[0].toUpperCase()+field.slice(1)
  if(v[field])root.dataset[attr]=v[field]
  else delete root.dataset[attr]
 }
 const customAccent=/^#[0-9a-f]{6}$/i.test(v.accentCustom||'')?v.accentCustom:null
 if(customAccent){
  const [r,g,b]=customAccent.slice(1).match(/../g).map(hex=>{
   const c=parseInt(hex,16)/255
   return c<=.04045?c/12.92:((c+.055)/1.055)**2.4
  })
  root.style.setProperty('--custom-ink',.2126*r+.7152*g+.0722*b>.179?'#000':'#fff')
  root.style.setProperty('--custom-accent',customAccent)
  root.dataset.vAccentCustom='1'
 }else{
  root.style.removeProperty('--custom-accent')
  root.style.removeProperty('--custom-ink')
  delete root.dataset.vAccentCustom
 }
 if(/^#[0-9a-f]{6}$/i.test(v.backgroundCustom||'')){
  root.style.setProperty('--custom-background',v.backgroundCustom)
  root.dataset.vBackgroundCustom='1'
 }else{
  root.style.removeProperty('--custom-background')
  delete root.dataset.vBackgroundCustom
 }
 root.dataset.bg=v.background?'pearl':baseBg
 if($('#landing') && !collectionMode){
  clock()
  if(!board.hidden)schedule()
 }
}
function syncAppearance(prefs){
 currentVisual=prefs.visual||{}
 baseBg=prefs.backdrop||'pearl'
 if(!appearance.open&&(!$('#studio')||$('#studio').hidden))previewVisual(currentVisual)
 if(prefs.welcome && currentVisual.splash!==false && prefs.motion &&
    currentVisual.motion!=='none' && !document.hidden &&
    !matchMedia('(prefers-reduced-motion: reduce)').matches){
  const welcome=node('div',salutation(new Date(),currentVisual.name))
  welcome.id='salute'
  welcome.setAttribute('aria-hidden','true')
  const remove=()=>{
   welcome.remove()
   for(const event of ['pointerdown','keydown','visibilitychange'])document.removeEventListener(event,remove,true)
  }
  for(const event of ['pointerdown','keydown','visibilitychange'])document.addEventListener(event,remove,true)
  welcome.onanimationend=remove
  document.body.append(welcome)
  setTimeout(remove,1500)
 }
}
function styleSample(key,id){
 const sample=node('span','')
 sample.className='styleSample'
 sample.dataset['v'+key[0].toUpperCase()+key.slice(1)]=id
 sample.dataset.kind=key
 sample.setAttribute('aria-hidden','true')
 if(key==='background')sample.dataset.swatch=id
 const index=Object.keys(visualCatalog[key]).indexOf(id)
 const glyph=node('span',({type:'Аа',tabs:'●  Сайт   ×',icons:'✦',buttons:'Далее',popup:'☰  Меню'})[key]||'')
 glyph.dataset.token=id
 if(key==='type')glyph.style.font='22px '+['Segoe UI','Segoe UI Light','Georgia','Consolas','Times New Roman','Verdana','Arial Narrow','Trebuchet MS','Calibri','Arial Black'][index]
 if(key==='motion')sample.style.setProperty('--tempo',[0,1.6,.72,2.1,2.7,.95,1.35,1.15,3,.32][index]+'s')
 if(key==='tabs'){
  sample.style.setProperty('--sample-radius',[16,0,18,7,3,5,12,19,10,14][index]+'px')
  if([5,7,8].includes(index)){glyph.style.background='var(--ink)';glyph.style.color='var(--inverted)'}
  if(index===1)glyph.style.borderBottom='2px solid var(--accent)'
  if([6,9].includes(index))glyph.style.background='color-mix(in srgb,var(--accent) 15%,var(--sheet))'
 }
 sample.append(glyph)
 return sample
}
function chooseStyle(field,current,apply){
 const key=popupFields[field]?'popup':field
 const box=$('#styleGallery')
 $('#styleHeading').textContent=allFields[field]
 $('#styleOptions').replaceChildren(...Object.entries(visualCatalog[key]).map(([id,title])=>{
  const button=node('button','')
  button.type='button'
  button.setAttribute('aria-pressed',current===id)
  button.dataset.value=id
  button.append(styleSample(key,id),node('span',title))
  button.onclick=()=>{box.close();apply(id)}
  return button
 }))
 $('#dismissStyle').onclick=()=>box.close()
 closeGalleries()
 box.show()
 $('#styleOptions [aria-pressed=true]')?.focus()
}
function editVisual(){
 if(appearance.open){$('#visualCancel').click();return}
 const defaults={...presetTokens(visualThemes[0]),background:'pearl',greeting:true,splash:true,name:''}
 let draft={...defaults,background:baseBg,...currentVisual}
 const home=!!$('#landing')&&!collectionMode
 let grid=false
 $('#studioModes').hidden=!home
 const name=$('#visualName'),greeting=$('#visualGreeting'),splash=$('#visualSplash')
 name.value=draft.name
 greeting.checked=draft.greeting
 splash.checked=draft.splash
 const tilesByKey={}
 const colors={accent:$('#visualAccent'),background:$('#visualBackground')}
 const inheritPopups=()=>{for(const key of Object.keys(popupFields))delete draft[key]}
 const refresh=()=>{
  $('#chooseClock small').textContent=visualCatalog.clock[draft.clock]
  clockSample($('#chooseClock .sample'),draft.clock,new Date())
  for(const [field,btn] of Object.entries(tilesByKey)){
   const key=popupFields[field]?'popup':field,id=draft[field]||draft[key]
   const sample=styleSample(key,id),custom=draft[key+'Custom']
   if(colors[key]){
    colors[key].value=custom||(key==='accent'?'#1d2430':'#ededed')
    if(custom){sample.replaceChildren();sample.style.background=custom}
   }
   btn.replaceChildren(sample,node("strong",allFields[field]),node("small",custom||visualCatalog[key][id]))
  }
  Array.from($('#themes').children).forEach((btn,i)=>{
   const matches=!draft.accentCustom&&Object.entries(presetTokens(visualThemes[i])).every(([k,v])=>v===draft[k])
   btn.setAttribute('aria-pressed',matches)
  })
  previewVisual(draft)
 }
 $('#chooseClock').onclick=()=>chooseClock(draft.clock,id=>{draft.clock=id;refresh()})
 $('#themes').replaceChildren(...visualThemes.map(theme=>{
  const btn=node('button',theme[0])
  btn.type='button'
  btn.dataset.swatch=theme[1]
  btn.onclick=()=>{inheritPopups();delete draft.accentCustom;Object.assign(draft,presetTokens(theme));refresh()}
  return btn
 }))
 $('#styles').replaceChildren(node('legend','Детали'))
 const sections={background:$('#backgroundStyles'),accent:$('#colorStyles')}
 for(const key of Object.keys(allFields)){
  if(key==='clock')continue
  const btn=tilesByKey[key]=node('button','')
  btn.type='button'
  btn.dataset.field=key
  btn.setAttribute('aria-haspopup','dialog')
  btn.onclick=()=>chooseStyle(key,draft[key+'Custom']?null:draft[key]||draft.popup,id=>{
   if(key==='popup')inheritPopups()
   if(colors[key])delete draft[key+'Custom']
   draft[key]=id
   refresh()
  })
  if(sections[key]){
   sections[key].querySelector('button')?.remove()
   sections[key].querySelector('label').before(btn)
   colors[key].oninput=()=>{draft[key+'Custom']=colors[key].value;refresh()}
  }else $('#styles').append(btn)
 }
 name.oninput=()=>{draft.name=name.value.trim();previewVisual(draft)}
 greeting.onchange=()=>{draft.greeting=greeting.checked;previewVisual(draft)}
 $('#visualReset').onclick=()=>{
  draft={...defaults}
  name.value='';greeting.checked=splash.checked=true;refresh()
 }
 function finish(save){
  closeGalleries()
  $('#details')?.close()
  if(appearance.open)appearance.close()
  draft.name=name.value.trim().replace(/[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/g,'')
  draft.greeting=greeting.checked
  draft.splash=splash.checked
  const layout=grid?finishGrid():null
  if(save){
   previewVisual(draft)
   window.cirrioAction(grid?'studio:'+JSON.stringify({visual:draft,board:layout}):'visual:'+JSON.stringify(draft))
  }else previewVisual(currentVisual)
  $('#visual').focus({preventScroll:true})
 }
 $('#visualCancel').onclick=()=>finish(false)
 appearance.oncancel=e=>{e.preventDefault();finish(false)}
 $('#visualForm').onsubmit=e=>{e.preventDefault();finish(true)}
 if(home){
  $('#design').onclick=()=>{
   closeGalleries()
   appearance.close()
   if(!grid){grid=true;startGrid()}
   else (board.children[selected]||$('#insert')).focus()
  }
  $('#editStyle').onclick=()=>appearance.show()
  $('#discard').onclick=()=>finish(false)
  $('#apply').onclick=()=>finish(true)
 }
 appearance.show()
 $('#visualScroll').scrollTop=0
 refresh()
}
$('#visual').onclick=editVisual

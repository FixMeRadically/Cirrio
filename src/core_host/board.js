const board=$('#board'),studio=$('#studio'),tileBar=$('#tiles'),searchBox=$('#search')
const names={clock:'Часы',utc:'Время UTC',progressDay:'Прогресс дня',progressYear:'Прогресс года',greeting:'Приветствие',date:'Дата',search:'Поиск',tiles:'Значки',calendar:'Календарь',link:'Ссылка',note:'Заметка',history:'История',bookmarks:'Закладки',downloads:'Загрузки',settings:'Настройки'}
for(const [key,name] of Object.entries(names))$('#type').add(new Option(name,key))
const block=(kind,x,y,w,h,text='')=>({kind,x,y,w,h,text,style:'light'})
const preset=()=>[block('clock',5,2,14,6),block('date',4,8,16,2),block('search',3,11,18,4),block('tiles',2,16,20,8)]
let saved=[],rows=[],selected=0,undo=[],redo=[],boardTick,lastBoard='[]'
const clamp=(n,lo,hi)=>Math.max(lo,Math.min(n,hi))
function syncBoard(items){
 if(!studio.hidden||lastBoard===JSON.stringify(items))return
 lastBoard=JSON.stringify(items)
 saved=items
 rows=structuredClone(items)
 drawBoard()
}
function place(el,r){
 el.style.gridArea=[r.y+1,r.x+1,'span '+r.h,'span '+r.w].join(' / ')
}
function schedule(){
 clearTimeout(boardTick)
 if(document.hidden||board.hidden)return
 const now=new Date(),date=now.toLocaleDateString('ru',{day:'numeric',month:'long',weekday:'long'})
 let seconds=false
 board.querySelectorAll('.clock,.date,.calendar,.greeting,.utc,.progressDay,.progressYear').forEach(el=>{
  const style=el.parentNode.dataset.style
  if(el.className==='utc'){
   el.textContent=now.toISOString().slice(11,16)+' UTC'
   return
  }
  if(el.className==='progressDay'||el.className==='progressYear'){
   const day=el.className==='progressDay'
   const from=day?new Date(now.getFullYear(),now.getMonth(),now.getDate()):new Date(now.getFullYear(),0,1)
   const to=day?new Date(now.getFullYear(),now.getMonth(),now.getDate()+1):new Date(now.getFullYear()+1,0,1)
   const progress=node('progress','')
   progress.value=(now-from)/(to-from)
   progress.setAttribute('aria-label',day?'День':'Год')
   el.replaceChildren(node('strong',(day?'День':'Год')+' · '+Math.floor(progress.value*100)+'%'),progress)
   return
  }
  if(el.className==='greeting'){el.textContent=salutation(now,displayVisual.name);return}
  if(el.className==='date'){el.textContent=date;return}
  if(el.className==='calendar'){
   if(el.dataset.day===date)return
   el.dataset.day=date
   el.replaceChildren(node('strong',now.toLocaleDateString('ru',{month:'long',year:'numeric'})))
   const first=(new Date(now.getFullYear(),now.getMonth(),1).getDay()+6)%7
   const days=new Date(now.getFullYear(),now.getMonth()+1,0).getDate()
   for(const day of ['Пн','Вт','Ср','Чт','Пт','Сб','Вс'])el.append(node('small',day))
   for(let i=1-first;i<=days;i++)el.append(node(i===now.getDate()?'b':'span',i>0?i:''))
   return
  }
  seconds||=style==='mono'
  renderTime(el,now,style)
 })
 const step=seconds?1000:60000
 boardTick=setTimeout(schedule,step-now.getTime()%step+25)
}
document.addEventListener('visibilitychange',schedule)
function select(i){
 selected=i
 const r=rows[i]
 Array.from(board.children).forEach((el,j)=>el.classList.toggle('picked',i===j))
 $('#erase').disabled=!r
 $('#undo').disabled=!undo.length
 $('#redo').disabled=!redo.length
 $('#look').hidden=!r||['search','tiles'].includes(r.kind)
 if(r&&r.kind!=='clock')$('#look').textContent='Вид модуля'
 if(r?.kind==='clock')$('#look').textContent='Часы · '+visualCatalog.clock[r.style]
 $('#change').hidden=!['note','link'].includes(r?.kind)
 $('#change').textContent=r?.kind==='link'?'Адрес':'Текст'
 $('#hint').textContent=r?names[r.kind]+' · '+r.w+' × '+r.h+'   /   Перемести мышью или стрелками. Потяни за угол или зажми Shift для изменения размера.':'Добавь модуль или восстанови исходный макет'
}
function drawBoard(){
 const editing=!studio.hidden,custom=editing||rows.length>0
 document.body.classList.toggle('custom',custom)
 document.body.classList.toggle('editing',editing)
 $('nav').hidden=editing
 $('#landing').hidden=custom
 board.hidden=!custom
 board.replaceChildren()
 tileBar.inert=searchBox.inert=editing
 if(!custom){$('#landing').append(searchBox,tileBar);clearTimeout(boardTick);clock();return}
 clearTimeout(tick)
 rows.forEach((r,i)=>{
  const el=node('div','')
  el.className='block';el.dataset.style=r.style;el.dataset.kind=r.kind
  if(r.kind!=='clock'&&visualCatalog.shapes[r.style])el.dataset.vShapes=r.style
  place(el,r)
  let inner
  if(r.kind==='tiles')inner=tileBar
  else if(r.kind==='search')inner=searchBox
  else if(['clock','date','calendar','note','greeting','utc','progressDay','progressYear'].includes(r.kind)){
   inner=node('div',r.text)
   inner.className=r.kind
   if(['calendar','note','progressDay','progressYear','utc'].includes(r.kind))el.classList.add('glass')
  }else{
   inner=node('button',r.kind==='link'?new URL(r.text).hostname:names[r.kind])
   inner.className='glass shortcut'
   inner.title=r.text||names[r.kind]
   inner.onclick=()=>send(r.kind==='link'?'visit:'+r.text:r.kind)
  }
  inner.inert=editing
  el.append(inner)
  if(editing){
   el.tabIndex=0;el.setAttribute('role','group');el.setAttribute('aria-label',names[r.kind])
   el.onfocus=()=>select(i)
   const grip=node('i','')
   grip.className='grip';el.append(grip)
   el.onpointerdown=e=>{
    if(e.button!==0)return
    el.focus({preventScroll:true});select(i)
    el.setPointerCapture(e.pointerId)
    const resize=e.target===grip,initial={...r},box=board.getBoundingClientRect()
    let moved=false
    el.onpointermove=p=>{
     if(!el.hasPointerCapture(p.pointerId))return
     const dx=Math.round(24*(p.clientX-e.clientX)/box.width),dy=Math.round(24*(p.clientY-e.clientY)/box.height)
     if(!moved&&(dx||dy)){snapshot();moved=true}
     adjust(initial,dx,dy,resize)
    }
    el.onlostpointercapture=()=>{el.onpointermove=null}
   }
   el.onkeydown=e=>{
    if(!['ArrowUp','ArrowDown','ArrowLeft','ArrowRight'].includes(e.key))return
    e.preventDefault();snapshot()
    adjust({...r},(e.key==='ArrowRight')-(e.key==='ArrowLeft'),(e.key==='ArrowDown')-(e.key==='ArrowUp'),e.shiftKey)
   }
  }
  board.append(el)
 })
 select(Math.min(selected,rows.length-1))
 schedule()
}
function adjust(start,dx,dy,resize){
 const r=rows[selected]
 if(resize){r.w=clamp(start.w+dx,2,24-start.x);r.h=clamp(start.h+dy,2,24-start.y)}
 else{r.x=clamp(start.x+dx,0,24-r.w);r.y=clamp(start.y+dy,0,24-r.h)}
 place(board.children[selected],r);select(selected)
}
function snapshot(){
 redo=[]
 undo.push(structuredClone(rows))
 if(undo.length>40)undo.shift()
}
function ask(kind,value,done){
 const dialog=$('#details'),input=dialog.querySelector('input')
 dialog.querySelector('h2').textContent=names[kind]
 input.placeholder=kind==='link'?'https://example.org':'Текст заметки'
 input.value=value;input.setCustomValidity('')
 input.oninput=()=>input.setCustomValidity('')
 dialog.querySelector('button').onclick=()=>dialog.close()
 dialog.querySelector('form').onsubmit=e=>{
  e.preventDefault()
  let text=input.value.trim()
  try{
   if(!text)throw Error()
   if(kind==='link'){
    const u=new URL(text.includes('://')?text:'https://'+text)
    if(!['http:','https:'].includes(u.protocol)||u.username||u.password||u.href.length>2048)throw Error()
    text=u.href
   }
  }catch{input.setCustomValidity('Проверь текст или адрес сайта');input.reportValidity();return}
  dialog.close();done(text)
 }
 dialog.showModal()
}
function startGrid(){
 studio.hidden=false;undo=[];redo=[];selected=0
 rows=saved.length?structuredClone(saved):preset()
 if(!saved.length)rows[0].style=displayVisual.clock||'light'
 drawBoard();board.firstChild.focus()
}
$('#insert').onclick=()=>{
 const kind=$('#type').value
 const existing=rows.findIndex(r=>r.kind===kind)
 if(existing>=0&&['tiles','search'].includes(kind)){board.children[existing].focus();return}
 if(rows.length>=24){$('#hint').textContent='Можно разместить до 24 модулей';return}
 function add(text){
  snapshot()
  const [w,h]=({search:[16,4],tiles:[18,7],clock:[5,6],calendar:[7,10],note:[7,5],date:[8,3],greeting:[10,3]})[kind]||[5,3]
  let best=null,area=0
  for(let j=0;j<=22;j++)for(let i=0;i<=22;i++){
   for(let width=Math.min(w,24-i);width>=2;width--){
    let height=Math.min(h,24-j)
    for(const r of rows){
     if(i+width>r.x&&i<r.x+r.w&&j<r.y+r.h)height=Math.min(height,r.y-j)
    }
    if(height>=2&&width*height>area){area=width*height;best=block(kind,i,j,width,height,text)}
   }
  }
  if(!best){undo.pop();$('#hint').textContent='Освободи место на сетке';return}
  if(kind==='clock')best.style=displayVisual.clock||'light'
  selected=rows.push(best)-1;drawBoard();board.lastChild.focus()
 }
 if(['link','note'].includes(kind))ask(kind,'',add);else add('')
}
$('#change').onclick=()=>{
 const r=rows[selected]
 ask(r.kind,r.text,text=>{snapshot();r.text=text;drawBoard()})
}
$('#erase').onclick=()=>{snapshot();rows.splice(selected,1);drawBoard()}
$('#look').onclick=()=>{
 const r=rows[selected]
 const apply=id=>{snapshot();r.style=id;drawBoard()}
 if(r.kind==='clock')chooseClock(r.style,apply)
 else chooseStyle('shapes',r.style==='light'?'round':r.style,apply)
}
function stepLayout(from,to){
 if(!from.length)return
 to.push(structuredClone(rows));rows=from.pop();selected=0;drawBoard()
}
$('#undo').onclick=()=>stepLayout(undo,redo)
$('#redo').onclick=()=>stepLayout(redo,undo)
$('#layout').onchange=e=>{
 const mode=e.target.value
 if(!mode)return
 snapshot()
 rows=({
  clear:[],
  day:[block('greeting',3,1,18,3),block('clock',5,4,14,6),block('date',4,10,16,2),block('search',3,13,18,4),block('tiles',2,17,20,7)],
  work:[block('greeting',1,1,14,3),block('search',1,5,14,4),block('tiles',1,10,14,7),block('calendar',16,1,7,13),block('downloads',16,15,7,3),block('history',16,19,7,3)],
  zen:[block('clock',7,5,10,7),block('search',5,14,14,4)]
 })[mode]
 for(const r of rows)if(r.kind==='clock')r.style=displayVisual.clock||'light'
 selected=0;e.target.value='';drawBoard()
}
$('#default').onclick=()=>{snapshot();rows=preset();selected=0;drawBoard()}
function finishGrid(){
 const unchangedDefault=!saved.length&&!undo.length
 const layout=unchangedDefault||JSON.stringify(rows)===JSON.stringify(preset())?[]:rows
 studio.hidden=true
 rows=structuredClone(saved)
 undo=[];redo=[]
 drawBoard()
 return layout
}
document.addEventListener('keydown',e=>{
 if(!studio.hidden&&!document.querySelector('dialog[open]')&&e.ctrlKey&&['KeyZ','KeyY'].includes(e.code)){
  e.preventDefault();$(e.code==='KeyY'||e.shiftKey?'#redo':'#undo').click()
 }
 if(e.key==='Escape'&&!studio.hidden&&!document.querySelector('dialog[open]'))$('#discard').click()
})

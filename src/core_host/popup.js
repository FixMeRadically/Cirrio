function popupStyle(prefs){
 const root=document.documentElement
 root.dataset.accent=prefs.menu_accent||0
 root.dataset.shape=prefs.menu_shape||0
 root.classList.toggle('compact',!!prefs.compact_menu)
}
function askCirrio(message,onConfirm){
 const box=document.createElement('dialog')
 box.className='cirrio-confirm'
 if(currentVisual.confirm)box.dataset.vPopup=currentVisual.confirm
 const title=document.createElement('h2')
 title.textContent=message
 const cancel=document.createElement('button'),yes=document.createElement('button')
 cancel.textContent='Отмена'
 cancel.autofocus=true
 yes.textContent='Подтвердить'
 yes.className='primary'
 cancel.onclick=()=>box.close()
 yes.onclick=e=>{if(e.isTrusted){box.close();onConfirm()}}
 box.onclose=()=>box.remove()
 box.append(title,cancel,yes)
 document.body.append(box)
 // Keep sensitive confirmations isolated from changes to the underlying list.
 box.showModal()
}
function closeGalleries(){
 for(const dialog of document.querySelectorAll('#styleGallery[open],#clockGallery[open]'))dialog.close()
}
document.addEventListener('keydown',e=>{
 if(e.key!=='Escape')return
 if(document.querySelector('dialog:modal'))return
 const open=document.querySelector('#styleGallery[open],#clockGallery[open]')||
  document.querySelector('dialog[open]:not(#appearance)')||document.querySelector('#appearance[open]')
 if(!open)return
 e.preventDefault()
 e.stopImmediatePropagation()
 if(open.dispatchEvent(new Event('cancel',{cancelable:true})))open.close()
},true)

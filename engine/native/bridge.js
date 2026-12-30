window.cirrioAction = action => chrome.send('cirrio', [action])
const downloadPanel = document.documentElement.dataset.page === 'downloads'
let lastDownloadState
let initialized = false
let updateTimer
window.receiveCirrio = json => {
  // Rebuilding identical rows while a button is pressed loses the click
  // and moves keyboard focus. Only update the journal when it changes.
  if (downloadPanel && json === lastDownloadState) return
  const data = JSON.parse(json)
  window.syncCirrio(data)
  clearTimeout(updateTimer)
  if (data.checking && !document.hidden)
    updateTimer = setTimeout(() => window.cirrioAction('sync'), 1000)
  initialized = true
  if (downloadPanel) lastDownloadState = json
}
window.cirrioError = () => {
  const message = document.querySelector('#message, output')
  if (message) message.textContent = 'Не удалось применить изменения. Проверь данные профиля.'
}
document.addEventListener('visibilitychange', () => {
  if (!document.hidden) window.cirrioAction('sync')
})
// A WebUI message sent before activation can be discarded. A page restored
// from Back/Forward also needs a fresh snapshot of the profile.
window.addEventListener('pageshow', event => {
  if (!initialized || event.persisted) window.cirrioAction('sync')
})
window.cirrioAction('sync')

if (downloadPanel) {
  setInterval(() => { if (!document.hidden) window.cirrioAction("sync") }, 1500)
}

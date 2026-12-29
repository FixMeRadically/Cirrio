window.cirrioAction = action => chrome.send('cirrio', [action])
window.receiveCirrio = json => window.syncCirrio(JSON.parse(json))
window.cirrioError = () => {
  const message = document.querySelector('#message, output')
  if (message) message.textContent = 'Не удалось применить изменения. Проверь данные профиля.'
}
document.addEventListener('visibilitychange', () => {
  if (!document.hidden) window.cirrioAction('sync')
})
window.cirrioAction('sync')

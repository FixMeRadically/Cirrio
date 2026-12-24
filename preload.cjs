const { contextBridge, ipcRenderer } = require('electron')
contextBridge.exposeInMainWorld('cirrio', {
  send: (action, data) => ipcRenderer.invoke('command', action, data),
  listen: (fn) => ipcRenderer.on('state', (_, state) => fn(state)),
})

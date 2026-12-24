import { contextBridge, ipcRenderer, webUtils } from 'electron'

contextBridge.exposeInMainWorld('zyan', {
  pathForFile: (file: File) => webUtils.getPathForFile(file),
  chooseExportPath: (defaultName: string) => ipcRenderer.invoke('export:chooseDest', defaultName),
  showInFolder: (path: string) => ipcRenderer.invoke('export:reveal', path),
  // synchronous on purpose: the files are tiny and the UI reads them while it initialises
  storage: {
    read: (name: string) => ipcRenderer.sendSync('storage:read', name) as string | null,
    write: (name: string, text: string) => ipcRenderer.sendSync('storage:write', name, text) as boolean,
  },
})

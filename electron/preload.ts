import { contextBridge, ipcRenderer, webUtils } from 'electron'

contextBridge.exposeInMainWorld('zyan', {
  pathForFile: (file: File) => webUtils.getPathForFile(file),
  chooseExportPath: (defaultName: string) => ipcRenderer.invoke('export:chooseDest', defaultName),
  showInFolder: (path: string) => ipcRenderer.invoke('export:reveal', path),
})

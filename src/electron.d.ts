/** Exposed by electron/preload.ts. */
interface Window {
  zyan: {
    /** The on-disk path of a file picked in the page. */
    pathForFile(file: File): string
    /** Opens a Save dialog; resolves to the chosen .mp4 path, or null when cancelled. */
    chooseExportPath(defaultName: string): Promise<string | null>
    showInFolder(path: string): Promise<void>
    /** JSON files in the app's data folder; `name` is one of the store names in src/storage.ts. */
    storage: {
      read(name: string): string | null
      write(name: string, text: string): boolean
    }
  }
}

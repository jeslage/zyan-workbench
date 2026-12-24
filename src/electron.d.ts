/** Exposed by electron/preload.ts. */
interface Window {
  zyan: {
    /** The on-disk path of a file picked in the page. */
    pathForFile(file: File): string
    /** Opens a Save dialog; resolves to the chosen .mp4 path, or null when cancelled. */
    chooseExportPath(defaultName: string): Promise<string | null>
    showInFolder(path: string): Promise<void>
  }
}

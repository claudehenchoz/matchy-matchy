// Minimal ambient types for the File System Access API. TypeScript's lib.dom
// doesn't ship these yet on every release line, so we declare just what we
// touch. The fallback `<input type="file">` path doesn't need any of this.

declare global {
  interface Window {
    showOpenFilePicker?: (options?: {
      multiple?: boolean;
      excludeAcceptAllOption?: boolean;
      types?: Array<{ description?: string; accept: Record<string, string[]> }>;
    }) => Promise<FileSystemFileHandle[]>;
  }

  interface FileSystemFileHandle {
    getFile(): Promise<File>;
    name: string;
    kind: 'file';
  }
}

export {};

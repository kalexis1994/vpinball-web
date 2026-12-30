declare module '@ffmpeg/core' {
  interface Core {
    FS: {
      writeFile(path: string, bytes: Uint8Array): void;
      readFile(path: string): Uint8Array;
      unlink(path: string): void;
    };
    exec(...args: string[]): number;
    reset(): void;
    setTimeout(milliseconds: number): void;
    setLogger(logger: (event: { message: string }) => void): void;
  }
  export default function create(options: { wasmBinary: ArrayBuffer }): Promise<Core>;
}

export interface BundleSource {
  path: string;
  blob: Blob;
}

export interface ExportRequest {
  kind: 'export';
  sources: BundleSource[];
  romSet?: string;
  /** Total uncompressed size when repacking a verified VPB. */
  originalBytes?: number;
}

export type BundleRequest = ExportRequest | { kind: 'read'; blob: Blob; entry?: number };

export interface BundleIndex {
  firmware: { status: 'undeclared' } | { status: 'missing' | 'embedded'; set: string };
  files: {
    path: string;
    role: 'table' | 'firmware' | 'backglass' | 'preview' | 'profile' | 'media' | 'asset';
    codec: 'stored' | 'zstd';
    offset: number;
    stored_size: number;
    original_size: number;
    sha256: string;
  }[];
}

export type BundleResponse =
  | { kind: 'chunk'; bytes: Uint8Array<ArrayBuffer>; readBytes: number }
  | { kind: 'done'; index: BundleIndex; footer?: Uint8Array<ArrayBuffer>; readBytes: number; wasmBytes: number }
  | { kind: 'error'; message: string };

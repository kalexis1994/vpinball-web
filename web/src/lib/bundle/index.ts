// Optional entry point. The player does not instantiate the VPB worker at startup.
export { inspectBundle, extractEntry, exportBundle } from './transfer';
export { withTemporaryBundle, writeBundleFile } from './destination';
export type { BundleIndex, BundleSource, ExportRequest } from './protocol';
export type { TransferOptions, TransferResult } from './transfer';

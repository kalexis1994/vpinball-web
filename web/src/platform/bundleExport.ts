import type { Dispatch } from './surface';
import type { selectBundle } from '../lib/bundle/selection';

type SavePicker = (options: { suggestedName: string; types: { description: string; accept: Record<string, string[]> }[] }) => Promise<FileSystemFileHandle>;
type Selection = Awaited<ReturnType<typeof selectBundle>>;

function picker() {
  return (window as Window & { showSaveFilePicker?: SavePicker }).showSaveFilePicker?.bind(window);
}

export class BundleExport {
  private active?: { id: string; controller: AbortController; selection?: Selection };

  constructor(private dispatch: Dispatch) {}

  close() {
    this.active?.controller.abort();
    this.active = undefined;
  }

  async prepare(id: string) {
    this.close();
    const job = { id, controller: new AbortController() };
    this.active = job;
    try {
      const { selectBundle } = await import('../lib/bundle/selection');
      const selection = await selectBundle(id);
      if (this.active !== job) return;
      this.active.selection = selection;
      await this.dispatch('bundle', ['review', { ...selection.review, download: !picker() }]);
    } catch (error) {
      if (this.active === job) await this.dispatch('bundle', ['failed', message(error)]);
    }
  }

  async save() {
    const job = this.active;
    if (!job?.selection) return;
    const { signal } = job.controller;
    const { review } = job.selection;
    try {
      const handle = await picker()?.({
        suggestedName: review.filename,
        types: [{ description: 'Visual Pinball Bundle', accept: { 'application/octet-stream': ['.vpb'] } }],
      });
      signal.throwIfAborted();
      const { selectBundle } = await import('../lib/bundle/selection');
      const current = await selectBundle(job.id);
      signal.throwIfAborted();
      if (current.review.problem || JSON.stringify(current.review) !== JSON.stringify(review)) {
        await this.prepare(job.id);
        return;
      }
      const { withTemporaryBundle, writeBundleFile } = await import('../lib/bundle/destination');
      let last = -Infinity;
      const options = {
        signal,
        onProgress: (read: number, written: number) => {
          const now = performance.now();
          if (now - last < 100 || this.active !== job) return;
          last = now;
          void this.dispatch('bundle', ['progress', read, written]);
        },
      };
      if (handle) {
        const result = await writeBundleFile(current.request, handle, options);
        if (!signal.aborted) await this.dispatch('bundle', ['saved', handle.name, result.writtenBytes]);
      } else {
        await withTemporaryBundle(current.request, async blob => {
          signal.throwIfAborted();
          // OPFS snapshots remain valid only while the file exists. Keep it until
          // the user confirms completion or leaves the review screen.
          const url = URL.createObjectURL(blob);
          try {
            const anchor = document.createElement('a');
            anchor.download = review.filename;
            anchor.href = url;
            anchor.click();
            await this.dispatch('bundle', ['saved', review.filename, blob.size]);
            if (!signal.aborted) await new Promise<void>(resolve => signal.addEventListener('abort', () => resolve(), { once: true }));
          } finally {
            URL.revokeObjectURL(url);
          }
        }, options);
      }
    } catch (error) {
      if (signal.aborted) return;
      if (error instanceof DOMException && error.name === 'AbortError') {
        await this.dispatch('bundle', ['review', { ...review, download: !picker() }]);
      } else {
        await this.dispatch('bundle', ['failed', message(error)]);
      }
    }
  }
}

function message(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

// Single-threaded FFmpeg runs in a disposable worker. Only picture tracks
// from the supplied archive are visible in its in-memory filesystem.
import create from '@ffmpeg/core';
import wasm from '@ffmpeg/core/wasm?url';

const ready = fetch(wasm).then(async response => {
  if (!response.ok) throw new Error('Cannot load the local video converter');
  return create({ wasmBinary: await response.arrayBuffer() });
});

self.onmessage = async ({ data }: MessageEvent<{ bytes: Uint8Array; format: string }>) => {
  try {
    const core = await ready;
    let diagnostic = '';
    core.setLogger(({ message }) => { diagnostic = message; });
    core.FS.writeFile('input', data.bytes);
    core.setTimeout(90_000);
    try {
      const status = core.exec('-loglevel', 'error', '-protocol_whitelist', 'file',
        '-f', data.format, '-i', 'input', '-map', '0:v:0', '-an',
        '-vf', "scale=w='min(512,iw)':h='min(512,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2",
        '-c:v', 'libvpx', '-pix_fmt', 'yuv420p', '-threads', '1', '-deadline', 'realtime',
        '-cpu-used', '5', '-crf', '10', '-b:v', '1M', '-fs', '33554433', 'out.webm');
      if (status !== 0) throw new Error(diagnostic || 'Unsupported video codec');
      const result = core.FS.readFile('out.webm');
      core.FS.unlink('out.webm');
      if (!result.length || result.length >= 32 * 1024 ** 2) throw new Error('Invalid converted video size');
      self.postMessage({ result }, { transfer: [result.buffer] });
    } finally {
      core.FS.unlink('input');
      core.reset();
    }
  } catch (error) {
    self.postMessage({ error: String(error) });
  }
};

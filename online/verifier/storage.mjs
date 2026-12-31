import { createHash } from 'node:crypto';
import { AwsClient } from 'aws4fetch';

// Only content-addressed keys from the operator's build manifest are reachable.
export async function downloadBundle(entry, env) {
  const account = env.R2_ACCOUNT_ID;
  const bucket = env.R2_BUCKET;
  if (!/^[0-9a-f]{32}$/.test(account ?? '') || !/^[a-z0-9-]{3,63}$/.test(bucket ?? '') ||
      !env.R2_ACCESS_KEY_ID || !env.R2_SECRET_ACCESS_KEY) throw new Error('Missing private storage configuration');
  const client = new AwsClient({
    accessKeyId: env.R2_ACCESS_KEY_ID, secretAccessKey: env.R2_SECRET_ACCESS_KEY,
    region: 'auto', service: 's3', retries: 0,
  });
  const url = `https://${account}.r2.cloudflarestorage.com/${bucket}/${entry.table}.vpb`;
  const request = await client.sign(url, { method: 'GET', redirect: 'error', signal: AbortSignal.timeout(45_000) });
  const response = await fetch(request);
  if (response.status !== 200 || !response.body || Number(response.headers.get('content-length')) !== entry.size) {
    await response.body?.cancel();
    throw new Error('Bundle unavailable');
  }
  // Stream into a single transferable backing store, including for large editions.
  const bytes = Buffer.allocUnsafeSlow(entry.size);
  const hash = createHash('sha256');
  let offset = 0;
  for await (const chunk of response.body) {
    if (offset + chunk.length > bytes.length) throw new Error('Oversized bundle');
    bytes.set(chunk, offset);
    hash.update(chunk);
    offset += chunk.length;
  }
  if (offset !== bytes.length || hash.digest('hex') !== entry.sha256) throw new Error('Bundle mismatch');
  return bytes;
}

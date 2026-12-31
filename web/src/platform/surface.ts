// A browser accessibility bridge for engine-provided semantics. Positions
// come from the same logical rectangles used by the GPU and spatial rays.
import { PreviewQueue } from './previews';
import type { TableEntry } from '../lib/types';

export type Dispatch = (kind: string, data?: unknown) => Promise<void>;
type Bounds = [number, number, number, number];
export interface NodeInfo {
  id: string;
  label: string;
  role: string;
  rect: Bounds;
  checked?: boolean | null;
  value?: string;
  range?: { value: number; max: number; step: number; text: string };
  disabled: boolean;
}
export interface Page {
  screen: string;
  live: boolean;
  bakeIndirect: boolean | null;
  modal: boolean;
  capture: boolean;
  measureGpu: boolean;
  focus: string;
  nodes: NodeInfo[];
  score?: Bounds;
  effect: [string, unknown] | null;
}

function position(el: HTMLElement, [left, top, width, height]: Bounds) {
  el.style.cssText = `left:${left}px;top:${top}px;width:${width}px;height:${height}px`;
}

export class Surface {
  private previews = new PreviewQueue();
  private layer = document.createElement('div');
  private peers = new Map<string, HTMLElement>();
  private files = document.createElement('input');
  private screen = '';
  private focus = '';
  private images = new Map<string, AbortController>();
  private editor?: HTMLInputElement;

  constructor(root: HTMLElement, private dispatch: Dispatch,
    private tables: () => TableEntry[], inspect: (files: File[]) => void) {
    this.layer.className = 'semantics';
    this.files.type = 'file';
    this.files.accept = '.zip,.vpx,.vpb,.directb2s';
    this.files.multiple = true;
    this.files.hidden = true;
    this.files.onchange = () => {
      inspect(Array.from(this.files.files ?? []));
      this.files.value = '';
    };
    root.append(this.layer);
    root.addEventListener('dragover', event => event.preventDefault());
    root.addEventListener('drop', event => {
      event.preventDefault();
      inspect(Array.from(event.dataTransfer?.files ?? []));
    });
  }

  pickFiles() { this.files.click(); }
  editText() { this.editor?.focus({ preventScroll: true }); }
  accountInput() { return this.editor?.isConnected ? this.editor.value : ''; }

  // This mirror is read by assistive technology only. No element receives
  // pointer input, and preview lifetimes are independent of accessibility.
  private create(n: NodeInfo) {
    if (n.role === 'edit') {
      const input = document.createElement('input');
      const code = n.id === 'code';
      input.type = code ? 'password' : n.id === 'email' ? 'email' : 'text';
      input.setAttribute('autocomplete', code ? 'one-time-code' : n.id);
      input.inputMode = code ? 'numeric' : n.id === 'email' ? 'email' : 'text';
      input.maxLength = code ? 8 : n.id === 'email' ? 254 : 20;
      input.spellcheck = false;
      input.oninput = () => void this.dispatch('accountText', code ? '*'.repeat(input.value.length) : input.value);
      input.onfocus = () => { if (this.focus !== n.id) void this.dispatch('focus', n.id); };
      input.onkeydown = event => {
        if (event.key !== 'Enter' || event.isComposing || event.repeat) return;
        event.preventDefault();
        input.blur();
        void this.dispatch('activate', ['account:' + (code ? 'verify' : n.id === 'email' ? 'send' : 'claim')]);
      };
      this.editor = input;
      return input;
    }
    if (n.role === 'search') {
      const input = document.createElement('input');
      input.type = 'search';
      input.oninput = () => void this.dispatch('search', input.value);
      input.onfocus = () => { if (this.focus !== n.id) void this.dispatch('focus', n.id); };
      this.editor = input;
      return input;
    }
    const peer = document.createElement('span');
    const role = semanticRoles[n.role];
    if (role) peer.setAttribute('role', role);
    if (role === 'heading') peer.setAttribute('aria-level', '1');
    if (n.role === 'ok' || n.role === 'warn') peer.className = 'badge-' + n.role;
    if (role === 'button' || role === 'link' || role === 'slider') {
      peer.tabIndex = -1;
      peer.onfocus = () => { if (this.focus !== n.id) void this.dispatch('focus', n.id); };
      // Screen readers can request activation without sending a pointer.
      peer.onclick = event => {
        if (event.detail === 0) void this.dispatch('activate', [n.id]);
      };
    }
    return peer;
  }

  show(page: Page, navigate: boolean) {
    this.focus = page.focus;
    const changed = this.screen !== page.screen;
    this.screen = page.screen;
    this.layer.setAttribute('role', page.modal ? 'dialog' : 'main');
    this.layer.setAttribute('aria-label', page.screen);
    if (page.modal) this.layer.setAttribute('aria-modal', 'true');
    else this.layer.removeAttribute('aria-modal');
    if (page.nodes.some(n => n.role === 'file')) this.layer.append(this.files);
    else this.files.remove();
    const next = new Map<string, HTMLElement>();
    const images = new Map<string, AbortController>();
    let focus: HTMLElement | undefined;
    for (const [i, n] of page.nodes.entries()) {
      const key = [page.screen, n.role, n.id || i].join('/');
      if (n.role === 'image') {
        const existing = this.images.get(key);
        const entry = existing ? undefined : this.tables().find(t => t.id === n.id);
        if (existing) images.set(key, existing);
        else if (entry) {
          const job = new AbortController();
          images.set(key, job);
          this.previews.request(entry, job.signal, n.value === 'preview' || !!entry.machine);
        }
      }
      const el = this.peers.get(key) ?? this.create(n);
      next.set(key, el);
      position(el, n.rect);
      if (el instanceof HTMLInputElement) {
        if (n.role !== 'edit' && el.value !== n.value && el !== document.activeElement) el.value = n.value ?? '';
        el.setAttribute('aria-label', n.label);
      } else if (n.range) {
        el.setAttribute('aria-label', n.label);
        el.setAttribute('aria-valuemin', '0');
        el.setAttribute('aria-valuemax', String(n.range.max));
        el.setAttribute('aria-valuenow', String(n.range.value));
        el.setAttribute('aria-valuetext', n.range.text);
      } else if (n.role === 'image') {
        el.setAttribute('aria-label', n.label);
      } else {
        const text = n.role === 'link' ? n.label : n.value ?? n.label;
        if (el.textContent !== text) el.textContent = text;
        if (n.role === 'monitor') el.setAttribute('aria-label', n.label);
      }
      if (n.disabled) el.setAttribute('aria-disabled', 'true');
      else el.removeAttribute('aria-disabled');
      if (n.checked != null) el.setAttribute('aria-pressed', String(n.checked));
      else el.removeAttribute('aria-pressed');
      if (!el.isConnected) this.layer.append(el);
      if (n.id && n.id === page.focus) focus = el;
    }
    for (const [key, el] of this.peers) {
      if (!next.has(key)) {
        if (el instanceof HTMLInputElement) el.value = '';
        el.remove();
      }
    }
    for (const [key, job] of this.images) if (!images.has(key)) job.abort();
    this.images = images;
    this.peers = next;
    this.previews.prune();
    if (changed || navigate) focus?.focus({ preventScroll: true });
  }
}

const semanticRoles: Record<string, string> = {
  heading: 'heading', image: 'img', monitor: 'complementary', link: 'link',
  range: 'slider', button: 'button', hold: 'button', plunger: 'button', file: 'button',
};

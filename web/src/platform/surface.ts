// A browser accessibility bridge for engine-provided semantics. Positions
// come from the same logical rectangles used by the GPU and spatial rays.
import { readThumbnail } from '../lib/library';
import { PreviewQueue } from './previews';
import { getHost } from '../lib/host';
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
  el.style.cssText = `position:absolute;left:${left}px;top:${top}px;width:${width}px;height:${height}px`;
}

export class Surface {
  private previews = new PreviewQueue();
  private layer = document.createElement('div');
  private peers = new Map<string, HTMLElement>();
  private files = document.createElement('input');
  private screen = '';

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

  private create(n: NodeInfo) {
    if (n.role === 'link') {
      const link = document.createElement('a');
      link.target = '_blank';
      link.rel = 'noopener noreferrer';
      link.dataset.action = n.id;
      link.onpointermove = event => {
        if (event.pointerType === 'mouse' && n.id !== this.focus) void this.dispatch('focus', n.id);
      };
      return link;
    }
    if (n.role === 'image') {
      const peer = document.createElement('span');
      peer.setAttribute('role', 'img');
      peer.setAttribute('aria-label', n.label);
      const entry = this.tables().find(t => t.id === n.id);
      if (entry && (n.value === 'preview' || entry.machine)) this.previews.request(entry, peer);
      else if (entry) void readThumbnail(entry).then(async bytes => {
        if (bytes && peer.isConnected)
          await (await getHost()).call('interfaceThumbnail', [n.id, new Uint8Array(bytes)], [bytes]);
      }).catch(error => console.warn('Thumbnail unavailable', error));
      return peer;
    }
    if (n.role === 'range' || n.role === 'search') {
      const field = document.createElement('input');
      field.type = n.role;
      if (n.role === 'range') {
        field.min = '0';
        field.max = String(n.range!.max);
        field.step = String(n.range!.step);
        // Keep keyboard and assistive input native. The engine maps pointers
        // to the painted rail, independently of the browser's thumb size.
        const forward = (phase: string, event: PointerEvent) =>
          void this.dispatch('range', [n.id, phase, event.pointerId, event.clientX, event.clientY]);
        // Chromium also runs a native touch drag after a cancelled pointerdown.
        field.addEventListener('touchstart', event => event.preventDefault(), { passive: false });
        field.onpointerdown = event => {
          if (event.button !== 0) return;
          event.preventDefault();
          field.setPointerCapture(event.pointerId);
          field.focus({ preventScroll: true });
          forward('down', event);
        };
        field.onpointermove = event => {
          if (field.hasPointerCapture(event.pointerId)) forward('move', event);
        };
        field.onpointerup = event => forward('up', event);
        field.onlostpointercapture = event => forward('cancel', event);
        field.oninput = () => void this.dispatch('activate', [n.id, field.valueAsNumber]);
      } else {
        field.oninput = () => void this.dispatch('search', field.value);
      }
      return field;
    }
    if (['button', 'file', 'hold', 'plunger'].includes(n.role)) {
      const button = document.createElement('button');
      button.type = 'button';
      button.dataset.control = n.role;
      button.dataset.action = n.id;
      if (n.role === 'file') button.onclick = () => this.files.click();
      if (n.role === 'button') button.onclick = () => void this.dispatch('activate', [n.id]);
      button.onpointermove = event => {
        if (event.pointerType === 'mouse' && (n.role === 'button' || n.role === 'file') && n.id !== this.focus) void this.dispatch('focus', n.id);
      };
      return button;
    }
    const node = document.createElement(n.role === 'heading' ? 'h1' : n.role === 'monitor' ? 'aside' : 'span');
    if (n.role === 'ok' || n.role === 'warn') node.className = 'badge-' + n.role;
    return node;
  }

  private focus = '';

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
    let focus: HTMLElement | undefined;
    for (const [i, n] of page.nodes.entries()) {
      const key = [page.screen, n.role, n.id || i].join('/');
      const el = this.peers.get(key) ?? this.create(n);
      next.set(key, el);
      position(el, n.rect);
      if (el instanceof HTMLInputElement) {
        if (n.range) {
          if (el.valueAsNumber !== n.range.value) el.valueAsNumber = n.range.value;
          el.setAttribute('aria-valuetext', n.range.text);
        } else if (el.value !== n.value && el !== document.activeElement) el.value = n.value!;
        el.onfocus = () => { if (this.focus !== n.id) void this.dispatch('focus', n.id); };
        el.setAttribute('aria-label', n.label);
      } else if (el instanceof HTMLAnchorElement) {
        el.href = n.value!;
        el.textContent = n.label;
      } else {
        const text = n.value ?? n.label;
        if (el.textContent !== text) el.textContent = text;
        if (n.role === 'monitor') el.setAttribute('aria-label', n.label);
      }
      if (el instanceof HTMLButtonElement) {
        el.disabled = n.disabled;
        if (n.checked != null) el.setAttribute('aria-pressed', String(n.checked));
        else el.removeAttribute('aria-pressed');
      }
      if (!el.isConnected) this.layer.append(el);
      if (n.id && n.id === page.focus) focus = el;
    }
    for (const [key, el] of this.peers) {
      if (!next.has(key)) el.remove();
    }
    this.peers = next;
    this.previews.prune();
    if (changed || navigate) focus?.focus({ preventScroll: true });
  }
}

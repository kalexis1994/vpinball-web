import type { Dispatch, Page } from './surface';
import * as player from '../lib/player';
import type { PlayerHost } from '../lib/host';
import { actionForKey } from '../lib/controls';
import { settings } from '../lib/settings';

export function connectEvents(host: PlayerHost, root: HTMLElement, page: () => Page | undefined, send: Dispatch, audio: () => void) {
  const active = new Set<number>();
  const forward = (kind: string, event: MouseEvent, pointer = 0) =>
    void host.call('interfacePointer', [kind, pointer, event.clientX, event.clientY]);
  root.addEventListener('contextmenu', event => {
    if (!(event.target instanceof HTMLAnchorElement)) event.preventDefault();
  });
  root.addEventListener('pointerdown', event => {
    audio();
    const el = event.target as HTMLElement;
    const cabinet = page()?.live && ['hold', 'plunger'].includes(el.dataset.control ?? '');
    if (cabinet) {
      event.preventDefault();
      el.setPointerCapture(event.pointerId);
    } else if (event.button !== 0 || !el.dataset.action) {
      return;
    }
    active.add(event.pointerId);
    forward('down', event, event.pointerId);
  });
  root.addEventListener('dblclick', event => {
    if (page()?.live) forward('double', event);
  });
  window.addEventListener('pointermove', event => {
    if (active.has(event.pointerId)) forward('move', event, event.pointerId);
  });
  const release = (event: PointerEvent) => {
    if (active.delete(event.pointerId)) forward('up', event, event.pointerId);
  };
  for (const kind of ['pointercancel', 'pointerup', 'lostpointercapture'] as const)
    window.addEventListener(kind, release);
  window.addEventListener('blur', () => {
    for (const pointer of active) void host.call('interfacePointer', ['up', pointer, 0, 0]);
    active.clear();
    void send('blur');
  });
  const activate = (p: Page, waitForRelease = false) => {
    // File selection and external links need the original user gesture.
    const controls = root.querySelectorAll<HTMLElement>('button[data-control=file], a[data-action]');
    const target = Array.from(controls).find(el => el.dataset.action === p.focus);
    if (target) target.click();
    else void send(waitForRelease ? 'key-press' : 'submit');
  };
  // Claim UI shortcuts before the table's window listener forwards raw keys.
  window.addEventListener('keydown', event => {
    const p = page();
    if (!p) return;
    audio();
    if (event.key === 'Escape') {
      if (!event.repeat) void send('back');
      return;
    }
    if (!p.capture && !event.isComposing && !event.ctrlKey && !event.metaKey && !event.altKey
      && !(event.target instanceof HTMLInputElement)
      && (event.code === 'KeyP' || event.code === 'KeyF')) {
      if (p.live && actionForKey(settings().keys, event.code)) return;
      event.preventDefault();
      if (!event.repeat) void send(event.code === 'KeyP' ? 'togglePause' : 'toggleFullscreen');
      return;
    }
    if (p.live) {
      if (event.repeat) return;
      if (event.code === 'KeyC') void send('camera');
      if (event.code === 'KeyB') void player.mark().then(m => {
        if (m) void send('notice', m.savedTo ?? m.name);
      });
      return;
    }
    if (p.capture) {
      event.preventDefault();
      if (!event.repeat) void send('bind', ['keys', event.code]);
      return;
    }
    if (event.target instanceof HTMLInputElement && event.key !== 'Tab') return;
    if (['Tab', 'ArrowUp', 'ArrowDown'].includes(event.key)) {
      event.preventDefault();
      void send(event.shiftKey || event.key === 'ArrowUp' ? 'previous' : 'next');
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      if (!event.repeat) activate(p, event.key === ' ');
    }
  }, { capture: true });
  window.addEventListener('keyup', event => {
    if (event.key === ' ' && !page()?.live) void send('key-release');
  });
  let last: boolean[] = [];
  function poll() {
    requestAnimationFrame(poll);
    const p = page();
    if (!p || p.live) return;
    const pad = navigator.getGamepads?.().find(device => device?.connected);
    if (!pad) { last = []; return; }
    const pressed = pad.buttons.map(b => b.pressed || b.value > 0.5);
    const index = pressed.findIndex((down, i) => down && !last[i]);
    last = pressed;
    if (index < 0) return;
    if (p.capture) void send('bind', ['pad', index]);
    else if (index === 0) activate(p);
    else if (index === 1) void send('back');
    else if (index === 12 || index === 13) void send(index === 12 ? 'previous' : 'next');
    else if (index === 14 || index === 15) {
      const field = root.querySelector<HTMLInputElement>('input[type=range]:focus');
      if (field) {
        field.stepUp(index === 14 ? -5 : 5);
        field.dispatchEvent(new Event('input'));
      }
    }
  }
  requestAnimationFrame(poll);
  return () => active.clear();
}

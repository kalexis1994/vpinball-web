import type { Dispatch, Page } from './surface';
import * as player from '../lib/player';
import { actionForKey } from '../lib/controls';
import { settings } from '../lib/settings';

export function connectEvents(canvas: HTMLCanvasElement, page: () => Page | undefined, send: Dispatch, audio: () => void) {
  const active = new Set<number>();
  const forward = (phase: string, event: MouseEvent, id: number) => {
    const rect = canvas.getBoundingClientRect();
    void send('pointer', [phase, id, event.clientX - rect.left, event.clientY - rect.top]);
  };
  canvas.addEventListener('contextmenu', event => event.preventDefault());
  canvas.addEventListener('pointerdown', event => {
    if (event.button !== 0) return;
    event.preventDefault();
    audio();
    if (document.activeElement instanceof HTMLInputElement) document.activeElement.blur();
    if (canvas.hasPointerCapture(event.pointerId) || event.isTrusted)
      canvas.setPointerCapture(event.pointerId);
    active.add(event.pointerId);
    forward('down', event, event.pointerId);
  });
  canvas.addEventListener('dblclick', event => {
    if (page()?.live) forward('double', event, 0);
  });
  canvas.addEventListener('pointermove', event => {
    if (active.has(event.pointerId)) forward('move', event, event.pointerId);
    else if (event.pointerType === 'mouse' && !page()?.live)
      forward('hover', event, event.pointerId);
  });
  for (const kind of ['pointercancel', 'pointerup', 'lostpointercapture'] as const)
    canvas.addEventListener(kind, event => {
      if (active.delete(event.pointerId))
        forward(kind === 'pointerup' ? 'up' : 'cancel', event, event.pointerId);
    });
  window.addEventListener('blur', () => {
    for (const id of active) void send('pointer', ['cancel', id, 0, 0]);
    active.clear();
    void send('blur');
  });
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
    // Keyboard focus can reach the accessibility mirror before the engine
    // returns the updated page. Queue the adjustment behind that focus event.
    const range = (event.target instanceof HTMLElement && event.target.getAttribute('role') === 'slider')
      || p.nodes.some(n => n.id === p.focus && n.range);
    if (range && ['Home', 'End', 'PageUp', 'PageDown', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'].includes(event.key)) {
      event.preventDefault();
      void send('adjust', event.key);
      return;
    }
    if (['Tab', 'ArrowUp', 'ArrowDown'].includes(event.key)) {
      event.preventDefault();
      void send(event.shiftKey || event.key === 'ArrowUp' ? 'previous' : 'next');
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      if (!event.repeat) void send(event.key === ' ' ? 'key-press' : 'submit');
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
    else if (index === 0) void send('submit');
    else if (index === 1) void send('back');
    else if (index === 12 || index === 13) void send(index === 12 ? 'previous' : 'next');
    else if (index === 14 || index === 15) void send('adjust', index === 14 ? 'PageDown' : 'PageUp');
  }
  requestAnimationFrame(poll);
  return () => active.clear();
}

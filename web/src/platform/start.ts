import { Catalog } from './catalog';
import { Accounts } from './accounts';
import { CardStandings } from './cardStandings';
import { Session } from './session';
import { Surface, type Page, type Dispatch } from './surface';
import { connectEvents } from './events';
import { getHost } from '../lib/host';
import { playerCanvas, setGiBakeEnabled, setPerformanceMonitor, startPlayer } from '../lib/player';
import { settings, updateSettings, type Settings } from '../lib/settings';

export async function start(root: HTMLElement) {
  const stage = document.createElement('div');
  const canvas = playerCanvas();
  stage.append(canvas);
  root.append(stage);
  let page: Page | undefined;
  let update: (() => void) | undefined;
  window.addEventListener('vpw-update', event => {
    update = (event as CustomEvent<() => void>).detail;
    if (page) void send('update');
  });
  await startPlayer(canvas);
  const host = await getHost();
  const size = () => ({ width: canvas.clientWidth, height: canvas.clientHeight });

  const send: Dispatch = async (event, data = null) => {
    const response = event === 'pointer'
      ? await host.call<string>('interfacePointer', data as [string, number, number, number])
      : await host.call<string>('interfaceEvent', [event, JSON.stringify(data)]);
    if (!response) return;
    const next: Page = JSON.parse(response);
    if (online && (next.screen !== page?.screen || event === 'catalog')) {
      if (next.screen === 'VPINBALL') void standings.refresh(true);
      else standings.stop();
    }
    if (page?.screen === 'Online' && next.screen !== 'Online') accounts.close();
    if (page?.live && !next.live) clearPointers();
    if (page?.measureGpu !== next.measureGpu) void setPerformanceMonitor(next.measureGpu);
    page = next;
    session.visibility(next.live);
    if (next.bakeIndirect != null) setGiBakeEnabled(next.bakeIndirect);
    surface.show(next, event === 'next' || event === 'previous');
    if (!next.effect) return;
    const [command, value] = next.effect;
    try {
      switch (command) {
        case 'pickFiles': surface.pickFiles(); break;
        case 'openLink': window.open(String(value), '_blank', 'noopener,noreferrer'); break;
        case 'editText': surface.editText(); break;
        case 'account': {
          const failed = googleError;
          googleError = false;
          await accounts.execute(String(value), surface.accountInput(), failed);
          break;
        }
        case 'launch': await session.launch(catalog.tables.find(t => t.id === value)); break;
        case 'ranked': await session.launch(catalog.tables.find(t => t.id === value), undefined, true); break;
        case 'settings': updateSettings(value as Settings); break;
        case 'fullscreen':
          try {
            if (document.fullscreenElement) await document.exitFullscreen();
            else await document.documentElement.requestFullscreen({ navigationUI: 'hide' });
          } catch (error) {
            console.warn('Full screen unavailable', error);
            await send('fullscreen', null);
          }
          break;
        case 'update': update?.(); break;
        case 'quit':
          await session.quit();
          await catalog.refresh();
          break;
        default: await catalog.execute(command, value);
      }
    } catch (error) { await send('error', String(error)); }
  };

  const catalog = new Catalog(send);
  const standings = new CardStandings(send, () => catalog.tables);
  const accounts = new Accounts(send, () => catalog.tables);
  const session = new Session(send);
  const surface = new Surface(root, send, () => catalog.tables, files => {
    if (page?.nodes.some(n => n.role === 'file')) void catalog.inspect(files);
  });
  const clearPointers = connectEvents(canvas, () => page, send, () => session.audioGesture());
  const params = new URLSearchParams(location.search);
  const online = import.meta.env.VITE_ONLINE === 'true';
  if (online) document.addEventListener('visibilitychange', () => {
    if (page?.screen === 'VPINBALL') void standings.refresh();
  });
  let googleError = params.get('online') === 'error';
  const fullscreen = () => document.fullscreenEnabled ? !!document.fullscreenElement : null;
  document.addEventListener('fullscreenchange', () => void send('fullscreen', fullscreen()));
  await send('init', { ...size(), settings: settings(), touch: navigator.maxTouchPoints > 0,
    fullscreen: fullscreen(), online,
    monitor: params.get('perf') === '1' });
  new ResizeObserver(() => void send('resize', size())).observe(canvas);
  if (update) await send('update');
  try {
    await catalog.refresh();
    if (online && params.has('online')) {
      const address = new URL(location.href);
      address.searchParams.delete('online');
      history.replaceState(null, '', address);
      await send('activate', ['online']);
    }
    if (import.meta.env.DEV && location.pathname.replace(/\/$/, '') === '/debug') await session.debug();
  } catch (error) { await send('error', String(error)); }
}

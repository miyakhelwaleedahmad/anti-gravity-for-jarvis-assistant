/** YouTube in JARVIS's own Chrome, with a stand-in for YouTube that has real videos of silence: tests/record/recorder.ts. */

import * as http from 'http';
import * as net from 'net';
import { findChromium, startChromium } from '../chromeHelper.js';
import { answer, realFetch, type Case, type Recording } from './recorder.js';

const video = (id: string, title: string, channel: string) => `<ytd-video-renderer><a id="video-title" href="/watch?v=${id}" title="${title}">${title}</a><ytd-channel-name><a>${channel}</a></ytd-channel-name><div id="metadata-line">1M views</div></ytd-video-renderer>`;
const VIDEOS = [
  '<ytd-ad-slot-renderer><a href="/watch?v=zzzzzzzzzzz" title="An advert">ad</a></ytd-ad-slot-renderer>', video('aaaaaaaaaaa', 'Python Tutorial for Beginners - Full Course', 'Code Academy'),
  video('bbbbbbbbbbb', 'Lofi hip hop radio - beats to relax/study to', 'Lofi Girl'), video('ccccccccccc', 'Funny cats compilation', ''), video('ddddddddddd', 'A page without a player', 'Nobody'), video('aaaaaaaaaaa', 'Python again', 'Code Academy'),
].join('');
/** The results come a moment after the page, as on YouTube. */
const results = (name: string, inside: string) => `<!doctype html><title>${name} - YouTube</title><ytd-search id="s"></ytd-search><script>setTimeout(() => { document.getElementById('s').innerHTML = ${JSON.stringify(inside)}; }, 400);</script>`;
const watch = (title: string, player: string) => `<!doctype html><title>${title} - YouTube</title><h1 class="title">${title}</h1>${player}`;
/** A page by its address; the rest of an address does not matter where a page has none of its own. */
const PAGES: Record<string, string> = {
  '/results': results('Results', VIDEOS), '/results?search_query=nothing': results('Nothing', ''),
  '/watch?v=aaaaaaaaaaa': watch('Python Tutorial for Beginners - Full Course', '<video src="/tone.wav" muted autoplay></video>'), '/watch?v=bbbbbbbbbbb': watch('Lofi hip hop radio - beats to relax/study to', '<video src="/tone.wav" muted></video>'),
  '/watch?v=ccccccccccc': watch('Funny cats compilation', '<video src="/tone.wav" muted autoplay></video>'), '/watch?v=ddddddddddd': watch('A page without a player', ''), '/mine': '<!doctype html><title>My work</title>',
};
const STEPS: Array<{ tool: string; args: Record<string, unknown> }> = [
  { tool: 'youtube_play', args: { action: 'play' } }, { tool: 'youtube_search', args: { query: 'python tutorial' } }, { tool: 'youtube_search', args: { query: ' lofi hip & hop ', open: 'best' } }, { tool: 'youtube_play', args: { action: 'pause' } }, { tool: 'youtube_play', args: { action: 'pause' } }, { tool: 'youtube_play', args: { action: 'play' } },
  { tool: 'youtube_search', args: { query: 'cats', open: 'first' } }, { tool: 'youtube_play', args: { action: 'pause', tab: 'lofi' } }, { tool: 'youtube_play', args: { action: 'play', tab: 'no such tab' } }, { tool: 'youtube_play', args: { action: 'pause', tab: 'my work' } }, { tool: 'youtube_search', args: { query: 'funny cats compilation', open: 'best' } },
  { tool: 'youtube_search', args: { query: 'page without a player', open: 'best' } }, { tool: 'youtube_search', args: { query: 'nothing', open: 'best' } }, { tool: 'youtube_search', args: { query: 'nothing' } }, { tool: 'site_search', args: { site: 'YouTube', query: 'python' } }, { tool: 'site_search', args: { site: 'wikipedia', query: 'tea & cake' } }, { tool: 'get_browser_tabs', args: {} },
];

/** Six seconds of silence that a player can really play. */
function silence(): Buffer {
  const data = Buffer.alloc(8_000 * 6, 128);
  const head = Buffer.alloc(44);
  head.write('RIFF', 0); head.writeUInt32LE(36 + data.length, 4); head.write('WAVEfmt ', 8); head.writeUInt32LE(16, 16); head.writeUInt16LE(1, 20); head.writeUInt16LE(1, 22);
  head.writeUInt32LE(8_000, 24); head.writeUInt32LE(8_000, 28); head.writeUInt16LE(1, 32); head.writeUInt16LE(8, 34); head.write('data', 36); head.writeUInt32LE(data.length, 40);
  return Buffer.concat([head, data]);
}

export const watching = (): Recording => ({
  name: 'watching',
  about: 'YouTube in JARVIS\'s own Chrome: results, the best one, playing and pausing',
  notHere: () => (findChromium() ? undefined : 'there is no Chrome'),
  async cases() {
    globalThis.fetch = realFetch;
    const sound = silence();
    const site = http.createServer((req, res) => {
      const at = req.url ?? '';
      if (at === '/tone.wav') { res.setHeader('Content-Type', 'audio/wav'); res.setHeader('Content-Length', sound.length); res.end(sound); return; }
      const page = PAGES[at] ?? PAGES[at.split('?')[0]!];
      res.statusCode = page ? 200 : 404; res.setHeader('Content-Type', 'text/html; charset=utf-8'); res.end(page ?? '');
    });
    await new Promise<void>((r) => site.listen(0, '127.0.0.1', () => r()));
    const base = `http://127.0.0.1:${(site.address() as net.AddressInfo).port}`;
    process.env['JARVIS_YOUTUBE_URL'] = `${base}/`;
    // The real internet is not there.
    const chrome = await startChromium(`${base}/mine`, ['--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1']);
    process.env['JARVIS_CDP_PORT'] = String(chrome.port);
    const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js') as any;
    const { listPages } = await import('../../perception/cdpClient.js') as any;
    for (let i = 0; i < 150 && !(await listPages(chrome.port)).some((p: any) => p.title === 'My work'); i++) await new Promise((r) => setTimeout(r, 100));
    const plain = (value: unknown): unknown => {
      const text = String(value).split(base).join('<site>').split(base.slice(7)).join('<site>').replace(/\([\d.]+ s in\)/g, '(n s in)').replace(/\b[0-9A-F]{32}\b/g, '<tab>').replace(/"windowId": \d+/g, '"windowId": 1')
        // A name that nobody knows, in the words of Chrome on Windows.
        .replace(/ERR_FAILED/g, 'ERR_NAME_NOT_RESOLVED');
      try { return JSON.parse(text); } catch { return text; }
    };
    const cases: Case[] = [{ in: 'the pages', out: PAGES }];
    try {
      for (const step of STEPS) cases.push({ in: step, out: plain(await answer(() => toolRegistryV2.get(step.tool).execute(step.args))) });
    } finally {
      delete process.env['JARVIS_YOUTUBE_URL']; delete process.env['JARVIS_CDP_PORT'];
      await chrome.stop(); site.close(); site.closeAllConnections();
    }
    return cases;
  },
});

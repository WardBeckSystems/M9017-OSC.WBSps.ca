/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * OSC, a tab of CONTROL: the faces of the TAP's Open Sound Control server, one more protocol of the tree.
 *
 * Why: the user asked for it (user, 2026-12-17: "a module that wraps this sdk
 * https://github.com/CNMAT/OpenSoundControl.org.git into a control like midi and ember and all the others. I would
 * like OSC to be just another protocol of the tree"). The TAP does the work (this repo's rust/: UDP and TCP :9017,
 * GET / POST /api/osc and /api/osc/monitor): every parameter of the tree, the one that IS-12, Ember+, ST 2138, SNMP
 * and RPC serve, is an OSC address. These three modules only show and set it.
 *
 * - OSC SERVER: CONTROL (clients may set), the port and where it is served, the counts, the subscribers (DROP).
 * - OSC TRY · SEND: an address and a value. TRY runs it on the tree as a client would (the answers show); SEND sends
 *   it from the TAP's OSC port to a device at HOST : PORT (its answers come back to the monitor).
 * - OSC MONITOR: every message in and out, decoded, for five minutes (PAUSE, CLEAR).
 *
 * The face polls only while it is shown. Used by the XTM's src/views/discovery-view.ts (the OSC tab of CONTROL).
 */

import { ShownTimer } from '../../src/modules/visible-loop';
import { registerApiHover, type ApiTarget } from '../../src/app/api-hover';
import { tapBase } from '../../src/core/tap-base';

/** The model number: the port it works on (user, 2026-12-17: "if it opperates on a port use that number"). */
const MODEL = 'M9017';
/** The TAP's address. Why: the face reads and sets the TAP's OSC server. */
const DAEMON = tapBase();
/** The poll period of the server module (ms). Why: the counts change, the settings slowly. */
const POLL_MS = 1000;
/** The poll period of the monitor (ms). Why: the strip must follow the traffic. */
const MON_MS = 300;
/** The rows kept on the strip (the TAP keeps five minutes). Why: the page must stay small. */
const STRIP_ROWS = 400;

/** Escapes text for HTML. Why: addresses and values from the network go into the page. */
const esc = (v: unknown) =>
  String(v ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]!));

/** One subscriber, as GET /api/osc gives it. */
interface Sub { peer: string; to: string | null; pattern: string; sent: number; for_s: number; left_s: number | null }
/** The reply of GET /api/osc. Why: the server module shows it. */
interface Osc {
  port: number; serving: boolean; local_only: boolean | null; control: boolean; protocol: string; addresses: number;
  packets: number; bad: number; limited: number; in: number; out: number; waiting: number; tcp: number;
  subscribers: Sub[]; announced: string[]; events: { t: number; msg: string }[];
}
/** One monitor row. */
interface Row { n: number; t: number; dir: 'in' | 'out'; peer: string; addr: string; args: string; did: string }
/** The reply of GET /api/osc/monitor. */
interface Monitor { rows: Row[]; next: number; paused: boolean }

/** A value as typed: a number, true/false, nothing, else text. Why: TRY and SEND send it as its OSC type. */
function parseArgs(text: string): unknown[] {
  const t = text.trim();
  if (!t) return [];
  return t.split(/\s+/).map((w) => {
    if (/^-?\d+$/.test(w)) return parseInt(w, 10);
    if (/^-?(\d+\.\d*|\.\d+|\d+)(e-?\d+)?$/i.test(w)) return parseFloat(w);
    if (w === 'true' || w === 'T') return true;
    if (w === 'false' || w === 'F') return false;
    if (w === 'nil' || w === 'N') return null;
    return w.replace(/^"(.*)"$/, '$1');
  });
}

/** The OSC SERVER, TRY · SEND and MONITOR modules. Why: the CONTROL rack mounts them in one element. */
export class OscView {
  private d: Osc | null = null;
  private online: boolean | null = null;
  private since = 0;
  private paused = false;

  /** Keeps the element that the view draws in. Why: build draws in it. */
  constructor(private el: HTMLElement) {}

  /** Draws the modules, connects the keys and starts the polls. Why: the CONTROL rack calls it once. */
  build(): this {
    const top = `<div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div>`;
    this.el.innerHTML = `
      <section class="dv-m498 osc-mod osc-srv" data-rack-break="page" data-rack-group="OSC" data-rack-units="3" style="--rack-units:3" aria-label="OSC SERVER">
        ${top}<div class="wbs-mod-does">OSC SERVER</div>
        <div class="osc-card">
          <div class="osc-keys"><button type="button" class="dv-key" data-osc="control" aria-pressed="false" title="Clients may set and fire while it is lit; off, OSC is read only">CONTROL</button></div>
          <div class="osc-big" data-osc-port></div>
          <div class="osc-state" data-osc-where></div>
          <div class="osc-counts" data-osc-counts></div>
          <div class="osc-sub-head">SUBSCRIBERS</div>
          <div class="snmp-tree osc-subs" data-osc-subs></div>
          <pre class="osc-log" data-osc-log aria-live="polite"></pre>
        </div>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>
      <section class="dv-m498 osc-mod osc-try" data-rack-group="OSC" data-rack-units="3" style="--rack-units:3" aria-label="OSC TRY AND SEND">
        ${top}<div class="wbs-mod-does">TRY · SEND</div>
        <div class="osc-card">
          <label class="osc-field">ADDRESS<input id="oscAddr" value="/faders/1/level" spellcheck="false" autocomplete="off"></label>
          <label class="osc-field">VALUE<input id="oscVal" placeholder="none: read it" spellcheck="false" autocomplete="off"></label>
          <div class="osc-keys"><button type="button" class="dv-key" data-osc="try" title="Run it on this console's tree, as a client would">TRY</button>
            <button type="button" class="dv-key" data-osc="list" title="Every address that ADDRESS matches (a pattern: * ? [1-4] {a,b} //)">LIST</button></div>
          <div class="snmp-tree osc-answer" data-osc-answer></div>
          <div class="osc-sub-head">SEND TO A DEVICE</div>
          <div class="osc-row"><label class="osc-field">HOST<input id="oscHost" placeholder="10.0.0.20" spellcheck="false" autocomplete="off"></label>
            <label class="osc-field osc-port">PORT<input id="oscPort" inputmode="numeric" placeholder="8000" autocomplete="off"></label></div>
          <div class="osc-keys"><button type="button" class="dv-key" data-osc="send" title="Send ADDRESS and VALUE from the TAP's OSC port to the device">SEND</button></div>
          <div class="osc-state" data-osc-sent></div>
        </div>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>
      <section class="dv-m498 osc-mod osc-mon" data-rack-group="OSC" data-rack-units="4" style="--rack-units:4" aria-label="OSC MONITOR">
        ${top}<div class="wbs-mod-does">MONITOR</div>
        <div class="osc-keys"><button type="button" class="dv-key" data-osc="pause" aria-pressed="false">PAUSE</button>
          <button type="button" class="dv-key" data-osc="clear">CLEAR</button></div>
        <div class="snmp-tree osc-strip" data-osc-strip></div>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>`;
    this.el.addEventListener('click', (e) => this.click(e));
    this.el.addEventListener('keydown', (e) => {
      if ((e as KeyboardEvent).key !== 'Enter') return;
      const id = (e.target as HTMLElement).id;
      if (id === 'oscAddr' || id === 'oscVal') this.tryIt();
      else if (id === 'oscHost' || id === 'oscPort') this.send();
    });
    registerApiHover((el) => this.apiOf(el));
    new ShownTimer(POLL_MS, () => this.poll()).watch(this.q('.osc-srv'));
    new ShownTimer(MON_MS, () => this.pollMonitor()).watch(this.q('.osc-mon'));
    return this;
  }

  /** Gives the element for a selector in this view. Why: each paint step finds its element so. */
  private q<T extends HTMLElement>(s: string): T { return this.el.querySelector<T>(s)!; }

  /** Posts JSON to the TAP. Gives the reply, or an error. Why: each key goes through it. */
  private post(path: string, body: unknown): Promise<any> {
    return fetch(`${DAEMON}${path}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
      .then(async (r) => { const j = await r.json().catch(() => null); return r.ok ? j : Promise.reject(j?.error ?? `HTTP ${r.status}`); });
  }

  /** Reads GET /api/osc and paints the server module. Why: its timer calls it while the module is shown. */
  private poll(): void {
    fetch(`${DAEMON}/api/osc`, { cache: 'no-store' })
      .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
      .then((d) => { this.online = true; this.d = d; this.render(); })
      .catch(() => { this.online = false; this.d = null; this.render(); });
  }

  /** Handles a click on a key. Why: one listener for the view. */
  private click(e: Event): void {
    const t = e.target as HTMLElement;
    const drop = t.closest<HTMLElement>('[data-osc-drop]')?.dataset.oscDrop;
    if (drop !== undefined) { this.post('/api/osc', { drop: +drop }).then((d) => { this.d = d; this.render(); }).catch(() => {}); return; }
    const k = t.closest<HTMLElement>('[data-osc]')?.dataset.osc;
    if (k === 'control' && this.d) this.post('/api/osc', { control: !this.d.control }).then((d) => { this.d = d; this.render(); }).catch(() => {});
    else if (k === 'try') this.tryIt();
    else if (k === 'list') this.list();
    else if (k === 'send') this.send();
    else if (k === 'pause') this.post('/api/osc/monitor', { pause: !this.paused }).then((m) => this.paintMonitor(m)).catch(() => {});
    else if (k === 'clear') this.post('/api/osc/monitor', { clear: true }).then(() => { this.q('[data-osc-strip]').innerHTML = ''; }).catch(() => {});
  }

  /** The ADDRESS field, a leading / added. */
  private addr(): string {
    const a = this.q<HTMLInputElement>('#oscAddr').value.trim();
    return a.startsWith('/') ? a : `/${a}`;
  }

  /** Shows answers on the TRY strip. */
  private answer(rows: [string, string, boolean?][]): void {
    this.q('[data-osc-answer]').innerHTML = rows.map(([a, v, bad]) =>
      `<div class="osc-r${bad ? ' osc-bad' : ''}"><span class="osc-a">${esc(a)}</span><span class="snmp-v">${esc(v)}</span></div>`).join('');
  }

  /** TRY: the message run on the tree; its answers shown. */
  private tryIt(): void {
    const args = parseArgs(this.q<HTMLInputElement>('#oscVal').value);
    this.post('/api/osc', { message: { address: this.addr(), args } })
      .then((r) => this.answer([...(r.replies as any[]).slice(0, 200).map((m): [string, string, boolean] => [m.address === '/wbs/error' ? `${m.args[0]}` : m.address, m.address === '/wbs/error' ? m.args[1] : m.text, m.address === '/wbs/error']), ['', r.did]]))
      .catch((e) => this.answer([['', String(e), true]]));
  }

  /** LIST: every address that ADDRESS matches. */
  private list(): void {
    this.post('/api/osc', { message: { address: '/wbs/list', args: [this.addr()] } })
      .then((r) => {
        const all = (r.replies as any[]).filter((m) => m.address === '/wbs/list').flatMap((m) => m.args as string[]);
        this.answer([...all.slice(0, 300).map((a): [string, string] => [a, '']), ['', `${all.length} addresses`]]);
      })
      .catch((e) => this.answer([['', String(e), true]]));
  }

  /** SEND: to HOST : PORT from the TAP's OSC port. */
  private send(): void {
    const host = this.q<HTMLInputElement>('#oscHost').value.trim();
    const port = parseInt(this.q<HTMLInputElement>('#oscPort').value, 10);
    const out = this.q('[data-osc-sent]');
    if (!host || !(port > 0 && port < 65536)) { out.textContent = 'HOST AND PORT FIRST'; return; }
    const args = parseArgs(this.q<HTMLInputElement>('#oscVal').value);
    this.post('/api/osc', { send: { host, port, address: this.addr(), args } })
      .then((r) => { out.textContent = `SENT ${r.sent} BYTES TO ${r.to}`; out.classList.remove('dv-err'); })
      .catch((e) => { out.textContent = String(e).toUpperCase(); out.classList.add('dv-err'); });
  }

  /** Paints the server module from the last reply. Why: poll and the keys call it. */
  private render(): void {
    const d = this.d;
    const ctl = this.q('[data-osc="control"]');
    const port = this.q('[data-osc-port]');
    const where = this.q('[data-osc-where]');
    if (this.online === false || !d) {
      port.textContent = this.online === false ? 'NO TAP' : '';
      where.textContent = '';
      ctl.classList.remove('dv-on');
      return;
    }
    ctl.classList.toggle('dv-on', d.control);
    ctl.setAttribute('aria-pressed', String(d.control));
    port.textContent = d.serving ? `PORT ${d.port}` : `PORT ${d.port} SHUT`;
    port.classList.toggle('dv-err', !d.serving);
    where.textContent = !d.serving ? 'NOT SERVED: THE PORT IS TAKEN'
      : `UDP · TCP SLIP · OSCQUERY · ${d.local_only ? 'THIS COMPUTER ONLY' : 'THE NETWORK'}${d.announced.length ? ' · BONJOUR' : ''}`;
    this.q('[data-osc-counts]').innerHTML = [
      ['ADDRESSES', d.addresses], ['IN', d.in], ['OUT', d.out], ['BAD', d.bad], ['TCP', d.tcp], ['LATER', d.waiting],
    ].map(([k, v]) => `<span><b>${v}</b> ${k}</span>`).join('');
    this.q('[data-osc-subs]').innerHTML = d.subscribers.length
      ? d.subscribers.map((s, i) => `<div class="osc-r"><span class="osc-a">${esc(s.to ?? s.peer)}</span><span class="snmp-v">${esc(s.pattern)} · ${s.sent}${s.left_s != null ? ` · ${s.left_s} S` : ''}</span>`
        + `<button type="button" class="dv-x" data-osc-drop="${i}" title="Stop its changes">×</button></div>`).join('')
      : '<div class="osc-r osc-none">NONE: A CLIENT SENDS /wbs/subscribe</div>';
    this.q('[data-osc-log]').textContent = d.events.slice(0, 6).map((e) => e.msg).join('\n');
  }

  /** Reads the monitor rows after `since` and paints them. Why: its timer calls it while the monitor is shown. */
  private pollMonitor(): void {
    fetch(`${DAEMON}/api/osc/monitor?since=${this.since}`, { cache: 'no-store' })
      .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
      .then((m: Monitor) => this.paintMonitor(m))
      .catch(() => {});
  }

  /** Paints PAUSE and the new rows. */
  private paintMonitor(m: Monitor): void {
    this.paused = m.paused;
    const p = this.q('[data-osc="pause"]');
    p.classList.toggle('dv-on', m.paused);
    p.setAttribute('aria-pressed', String(m.paused));
    if (m.next) this.since = m.next;
    if (!m.rows?.length) return;
    const strip = this.q('[data-osc-strip]');
    const atEnd = strip.scrollTop + strip.clientHeight > strip.scrollHeight - 30;
    strip.insertAdjacentHTML('beforeend', m.rows.map((r) => this.row(r)).join(''));
    while (strip.childElementCount > STRIP_ROWS) strip.firstElementChild!.remove();
    if (atEnd) strip.scrollTop = strip.scrollHeight;
  }

  /** One row of the strip as HTML. */
  private row(r: Row): string {
    const t = new Date(r.t * 1000);
    const hms = `${t.toLocaleTimeString([], { hour12: false })}.${String(t.getMilliseconds()).padStart(3, '0')}`;
    const bad = /refused|error|no such|CONTROL is off/i.test(r.did) || r.addr === '/wbs/error';
    return `<div class="osc-m osc-${r.dir}${bad ? ' osc-bad' : ''}" title="${esc(r.peer)}"><span class="osc-t">${hms}</span><span class="osc-d">${r.dir === 'in' ? 'IN' : 'OUT'}</span>`
      + `<span class="osc-a">${esc(r.addr)}</span><span class="snmp-v">${esc(r.args)}</span><span class="osc-did">${esc(r.did)}</span></div>`;
  }

  /** Gives what a control here is on the TAP. Why: the card that a resting pointer opens shows it. */
  private apiOf(el: Element): ApiTarget | null {
    if (!this.el.contains(el)) return null;
    const h = el as HTMLElement, d = this.d;
    const module = 'OSC';
    const does = 'Open Sound Control on UDP and TCP :9017: every parameter of the tree an OSC address, read, set, fired and followed';
    const k = h.closest<HTMLElement>('[data-osc]')?.dataset.osc;
    if (k === 'control') return { module, does, control: 'CONTROL', value: d?.control ? 'on' : 'off', range: 'true | false', method: 'POST', path: '/api/osc', body: { control: !d?.control }, read: '/api/osc → control' };
    if (k === 'try') return { module: 'OSC TRY', does, control: 'TRY', value: this.addr(), method: 'POST', path: '/api/osc', body: { message: { address: this.addr(), args: parseArgs(this.q<HTMLInputElement>('#oscVal').value) } } };
    if (k === 'list') return { module: 'OSC TRY', does, control: 'LIST', value: this.addr(), method: 'POST', path: '/api/osc', body: { message: { address: '/wbs/list', args: [this.addr()] } } };
    if (k === 'send') return { module: 'OSC SEND', does: 'A message from the TAP\'s OSC port to a device', control: 'SEND', value: this.addr(), method: 'POST', path: '/api/osc', body: { send: { host: '…', port: 8000, address: this.addr(), args: [] } } };
    if (k === 'pause' || k === 'clear') return { module: 'OSC MONITOR', does: 'Every OSC message in and out, decoded, five minutes', control: k.toUpperCase(), value: k === 'pause' ? String(this.paused) : '', method: 'POST', path: '/api/osc/monitor', body: k === 'pause' ? { pause: !this.paused } : { clear: true }, read: '/api/osc/monitor → paused' };
    return null;
  }
}

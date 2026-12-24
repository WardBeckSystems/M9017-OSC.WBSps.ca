/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * OSC (Open Sound Control), a tab of CONTROL: the faces of the TAP's Open Sound Control server, one more protocol of
 * the tree.
 *
 * Why: the user asked for it (user, 2026-12-17: "a module that wraps this sdk
 * https://github.com/CNMAT/OpenSoundControl.org.git into a control like midi and ember and all the others. I would
 * like OSC to be just another protocol of the tree"). The TAP does the work (this repository's rust/: UDP (User
 * Datagram Protocol) and TCP (Transmission Control Protocol) :9017, GET / POST /api/osc and /api/osc/monitor): every
 * parameter of the tree, the one that IS-12, Ember+, ST 2138, SNMP (Simple Network Management Protocol) and RPC (Remote
 * Procedure Call) serve, is an OSC address. These three modules only show and set it.
 *
 * - OSC SERVER: CONTROL (clients may set), the port and where it is served, the counts, the subscribers (DROP).
 * - OSC TRY · SEND: an address and a value. TRY runs it on the tree as a client would (the answers show); SEND sends
 *   it from the TAP's OSC port to a device at HOST : PORT (its answers come back to the monitor).
 * - OSC MONITOR: every message in and out, decoded, for five minutes (PAUSE, CLEAR).
 *
 * The face polls only while it is shown. Used by the XTM's (Ward-Beck XTM console's) src/views/discovery-view.ts (the
 * OSC tab of CONTROL).
 */

import { ShownTimer } from '../../src/modules/visible-loop';
import { registerApiHover, type ApiTarget } from '../../src/app/api-hover';
import { tapBase } from '../../src/core/tap-base';

/** The model number: the port it works on (user, 2026-12-17: "if it opperates on a port use that number"). */
const MODEL = 'M9017';
/** The TAP's address. Why: the face reads and sets the TAP's OSC server. */
const DAEMON = tapBase();
/** The poll period of the server module (milliseconds). Why: the counts change, the settings slowly. */
const POLL_MILLISECONDS = 1000;
/** The poll period of the monitor (milliseconds). Why: the strip must follow the traffic. */
const MONITOR_POLL_MILLISECONDS = 300;
/** The rows kept on the strip (the TAP keeps five minutes). Why: the page must stay small. */
const STRIP_ROWS = 400;

/** Escapes text for HTML (HyperText Markup Language). Why: addresses and values from the network go into the page. */
const escapeHtml = (value: unknown) =>
  String(value ?? '').replace(/[&<>"]/g, (character) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[character]!));

/** One subscriber, as GET /api/osc gives it (the wire's names). */
interface Subscriber { peer: string; to: string | null; pattern: string; sent: number; for_s: number; left_s: number | null }
/** The reply of GET /api/osc. Why: the server module shows it. */
interface Osc {
  port: number; serving: boolean; local_only: boolean | null; control: boolean; protocol: string; addresses: number;
  packets: number; bad: number; limited: number; in: number; out: number; waiting: number; tcp: number;
  subscribers: Subscriber[]; announced: string[]; events: { t: number; msg: string }[];
}
/** One monitor row (the wire's names). */
interface Row { n: number; t: number; dir: 'in' | 'out'; peer: string; addr: string; args: string; did: string }
/** The reply of GET /api/osc/monitor. */
interface Monitor { rows: Row[]; next: number; paused: boolean }

/** A value as typed: a number, true/false, nothing, else text. Why: TRY and SEND send it as its OSC type. */
function parseArguments(text: string): unknown[] {
  const trimmed = text.trim();
  if (!trimmed) return [];
  return trimmed.split(/\s+/).map((word) => {
    if (/^-?\d+$/.test(word)) return parseInt(word, 10);
    if (/^-?(\d+\.\d*|\.\d+|\d+)(e-?\d+)?$/i.test(word)) return parseFloat(word);
    if (word === 'true' || word === 'T') return true;
    if (word === 'false' || word === 'F') return false;
    if (word === 'nil' || word === 'N') return null;
    return word.replace(/^"(.*)"$/, '$1');
  });
}

/** The OSC SERVER, TRY · SEND and MONITOR modules. Why: the CONTROL rack mounts them in one element. */
export class OscView {
  private status: Osc | null = null;
  private online: boolean | null = null;
  private since = 0;
  private paused = false;

  /** Keeps the element that the view draws in. Why: build draws in it. */
  constructor(private element: HTMLElement) {}

  /** Draws the modules, connects the keys and starts the polls. Why: the CONTROL rack calls it once. */
  build(): this {
    const top = `<div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div>`;
    this.element.innerHTML = `
      <section class="dv-m498 osc-mod osc-srv" data-rack-break="page" data-rack-group="OSC" data-rack-units="3" style="--rack-units:3" aria-label="OSC SERVER">
        ${top}<div class="wbs-mod-does">OSC SERVER</div>
        <div class="osc-card">
          <div class="osc-keys"><button type="button" class="wbs-key dv-key" data-osc="control" aria-pressed="false" title="Clients may set and fire while it is lit; off, OSC is read only">CONTROL</button></div>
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
          <div class="osc-keys"><button type="button" class="wbs-key dv-key" data-osc="try" title="Run it on this console's tree, as a client would">TRY</button>
            <button type="button" class="wbs-key dv-key" data-osc="list" title="Every address that ADDRESS matches (a pattern: * ? [1-4] {a,b} //)">LIST</button></div>
          <div class="snmp-tree osc-answer" data-osc-answer></div>
          <div class="osc-sub-head">SEND TO A DEVICE</div>
          <div class="osc-row"><label class="osc-field">HOST<input id="oscHost" placeholder="10.0.0.20" spellcheck="false" autocomplete="off"></label>
            <label class="osc-field osc-port">PORT<input id="oscPort" inputmode="numeric" placeholder="8000" autocomplete="off"></label></div>
          <div class="osc-keys"><button type="button" class="wbs-key dv-key" data-osc="send" title="Send ADDRESS and VALUE from the TAP's OSC port to the device">SEND</button></div>
          <div class="osc-state" data-osc-sent></div>
        </div>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>
      <section class="dv-m498 osc-mod osc-mon" data-rack-group="OSC" data-rack-units="4" style="--rack-units:4" aria-label="OSC MONITOR">
        ${top}<div class="wbs-mod-does">MONITOR</div>
        <div class="osc-keys"><button type="button" class="wbs-key dv-key" data-osc="pause" aria-pressed="false">PAUSE</button>
          <button type="button" class="wbs-key dv-key" data-osc="clear">CLEAR</button></div>
        <div class="snmp-tree osc-strip" data-osc-strip></div>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>`;
    this.element.addEventListener('click', (clickEvent) => this.click(clickEvent));
    this.element.addEventListener('keydown', (keyEvent) => {
      if ((keyEvent as KeyboardEvent).key !== 'Enter') return;
      const identifier = (keyEvent.target as HTMLElement).id;
      if (identifier === 'oscAddr' || identifier === 'oscVal') this.tryIt();
      else if (identifier === 'oscHost' || identifier === 'oscPort') this.send();
    });
    registerApiHover((hovered) => this.apiOf(hovered));
    new ShownTimer(POLL_MILLISECONDS, () => this.poll()).watch(this.find('.osc-srv'));
    new ShownTimer(MONITOR_POLL_MILLISECONDS, () => this.pollMonitor()).watch(this.find('.osc-mon'));
    return this;
  }

  /** Gives the element for a selector in this view. Why: each paint step finds its element so. */
  private find<Found extends HTMLElement>(selector: string): Found { return this.element.querySelector<Found>(selector)!; }

  /** Posts JSON (JavaScript Object Notation) to the TAP. Gives the reply, or an error. Why: each key goes through it. */
  private post(path: string, body: unknown): Promise<any> {
    return fetch(`${DAEMON}${path}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
      .then(async (response) => {
        const reply = await response.json().catch(() => null);
        return response.ok ? reply : Promise.reject(reply?.error ?? `HTTP ${response.status}`);
      });
  }

  /** Reads GET /api/osc and paints the server module. Why: its timer calls it while the module is shown. */
  private poll(): void {
    fetch(`${DAEMON}/api/osc`, { cache: 'no-store' })
      .then((response) => (response.ok ? response.json() : Promise.reject(response.status)))
      .then((status) => { this.online = true; this.status = status; this.render(); })
      .catch(() => { this.online = false; this.status = null; this.render(); });
  }

  /** Handles a click on a key. Why: one listener for the view. */
  private click(clickEvent: Event): void {
    const target = clickEvent.target as HTMLElement;
    const drop = target.closest<HTMLElement>('[data-osc-drop]')?.dataset.oscDrop;
    if (drop !== undefined) { this.post('/api/osc', { drop: +drop }).then((status) => { this.status = status; this.render(); }).catch(() => {}); return; }
    const key = target.closest<HTMLElement>('[data-osc]')?.dataset.osc;
    if (key === 'control' && this.status) this.post('/api/osc', { control: !this.status.control }).then((status) => { this.status = status; this.render(); }).catch(() => {});
    else if (key === 'try') this.tryIt();
    else if (key === 'list') this.list();
    else if (key === 'send') this.send();
    else if (key === 'pause') this.post('/api/osc/monitor', { pause: !this.paused }).then((monitor) => this.paintMonitor(monitor)).catch(() => {});
    else if (key === 'clear') this.post('/api/osc/monitor', { clear: true }).then(() => { this.find('[data-osc-strip]').innerHTML = ''; }).catch(() => {});
  }

  /** The ADDRESS field, a leading / added. */
  private address(): string {
    const typed = this.find<HTMLInputElement>('#oscAddr').value.trim();
    return typed.startsWith('/') ? typed : `/${typed}`;
  }

  /** The VALUE field as arguments. */
  private typedArguments(): unknown[] {
    return parseArguments(this.find<HTMLInputElement>('#oscVal').value);
  }

  /** Shows answers on the TRY strip. */
  private answer(rows: [string, string, boolean?][]): void {
    this.find('[data-osc-answer]').innerHTML = rows.map(([address, value, bad]) =>
      `<div class="osc-r${bad ? ' osc-bad' : ''}"><span class="osc-a">${escapeHtml(address)}</span><span class="snmp-v">${escapeHtml(value)}</span></div>`).join('');
  }

  /** TRY: the message run on the tree; its answers shown. */
  private tryIt(): void {
    this.post('/api/osc', { message: { address: this.address(), args: this.typedArguments() } })
      .then((reply) => this.answer([
        ...(reply.replies as any[]).slice(0, 200).map((message): [string, string, boolean] => {
          const isError = message.address === '/wbs/error';
          return [isError ? `${message.args[0]}` : message.address, isError ? message.args[1] : message.text, isError];
        }),
        ['', reply.did],
      ]))
      .catch((failure) => this.answer([['', String(failure), true]]));
  }

  /** LIST: every address that ADDRESS matches. */
  private list(): void {
    this.post('/api/osc', { message: { address: '/wbs/list', args: [this.address()] } })
      .then((reply) => {
        const all = (reply.replies as any[]).filter((message) => message.address === '/wbs/list').flatMap((message) => message.args as string[]);
        this.answer([...all.slice(0, 300).map((address): [string, string] => [address, '']), ['', `${all.length} addresses`]]);
      })
      .catch((failure) => this.answer([['', String(failure), true]]));
  }

  /** SEND: to HOST : PORT from the TAP's OSC port. */
  private send(): void {
    const host = this.find<HTMLInputElement>('#oscHost').value.trim();
    const port = parseInt(this.find<HTMLInputElement>('#oscPort').value, 10);
    const out = this.find('[data-osc-sent]');
    if (!host || !(port > 0 && port < 65536)) { out.textContent = 'HOST AND PORT FIRST'; return; }
    this.post('/api/osc', { send: { host, port, address: this.address(), args: this.typedArguments() } })
      .then((reply) => { out.textContent = `SENT ${reply.sent} BYTES TO ${reply.to}`; out.classList.remove('dv-err'); })
      .catch((failure) => { out.textContent = String(failure).toUpperCase(); out.classList.add('dv-err'); });
  }

  /** Paints the server module from the last reply. Why: poll and the keys call it. */
  private render(): void {
    const status = this.status;
    const controlKey = this.find('[data-osc="control"]');
    const port = this.find('[data-osc-port]');
    const where = this.find('[data-osc-where]');
    if (this.online === false || !status) {
      port.textContent = this.online === false ? 'NO TAP' : '';
      where.textContent = '';
      controlKey.classList.remove('dv-on');
      controlKey.setAttribute('aria-pressed', 'false');
      return;
    }
    controlKey.classList.toggle('dv-on', status.control);
    controlKey.setAttribute('aria-pressed', String(status.control));
    port.textContent = status.serving ? `PORT ${status.port}` : `PORT ${status.port} SHUT`;
    port.classList.toggle('dv-err', !status.serving);
    where.textContent = !status.serving ? 'NOT SERVED: THE PORT IS TAKEN'
      : `UDP · TCP SLIP · OSCQUERY · ${status.local_only ? 'THIS COMPUTER ONLY' : 'THE NETWORK'}${status.announced.length ? ' · BONJOUR' : ''}`;
    this.find('[data-osc-counts]').innerHTML = [
      ['ADDRESSES', status.addresses], ['IN', status.in], ['OUT', status.out], ['BAD', status.bad], ['TCP', status.tcp], ['LATER', status.waiting],
    ].map(([name, count]) => `<span><b>${count}</b> ${name}</span>`).join('');
    this.find('[data-osc-subs]').innerHTML = status.subscribers.length
      ? status.subscribers.map((subscriber, subscriberIndex) => `<div class="osc-r"><span class="osc-a">${escapeHtml(subscriber.to ?? subscriber.peer)}</span>`
        + `<span class="snmp-v">${escapeHtml(subscriber.pattern)} · ${subscriber.sent}${subscriber.left_s != null ? ` · ${subscriber.left_s} S` : ''}</span>`
        + `<button type="button" class="dv-x" data-osc-drop="${subscriberIndex}" title="Stop its changes">×</button></div>`).join('')
      : '<div class="osc-r osc-none">NONE: A CLIENT SENDS /wbs/subscribe</div>';
    this.find('[data-osc-log]').textContent = status.events.slice(0, 6).map((event) => event.msg).join('\n');
  }

  /** Reads the monitor rows after `since` and paints them. Why: its timer calls it while the monitor is shown. */
  private pollMonitor(): void {
    fetch(`${DAEMON}/api/osc/monitor?since=${this.since}`, { cache: 'no-store' })
      .then((response) => (response.ok ? response.json() : Promise.reject(response.status)))
      .then((monitor: Monitor) => this.paintMonitor(monitor))
      .catch(() => {});
  }

  /** Paints PAUSE and the new rows. */
  private paintMonitor(monitor: Monitor): void {
    this.paused = monitor.paused;
    const pauseKey = this.find('[data-osc="pause"]');
    pauseKey.classList.toggle('dv-on', monitor.paused);
    pauseKey.setAttribute('aria-pressed', String(monitor.paused));
    if (monitor.next) this.since = monitor.next;
    if (!monitor.rows?.length) return;
    const strip = this.find('[data-osc-strip]');
    const atEnd = strip.scrollTop + strip.clientHeight > strip.scrollHeight - 30;
    strip.insertAdjacentHTML('beforeend', monitor.rows.map((row) => this.row(row)).join(''));
    while (strip.childElementCount > STRIP_ROWS) strip.firstElementChild!.remove();
    if (atEnd) strip.scrollTop = strip.scrollHeight;
  }

  /** One row of the strip as HTML. */
  private row(row: Row): string {
    const time = new Date(row.t * 1000);
    const clock = `${time.toLocaleTimeString([], { hour12: false })}.${String(time.getMilliseconds()).padStart(3, '0')}`;
    const bad = /refused|error|no such|CONTROL is off/i.test(row.did) || row.addr === '/wbs/error';
    return `<div class="osc-m osc-${row.dir}${bad ? ' osc-bad' : ''}" title="${escapeHtml(row.peer)}"><span class="osc-t">${clock}</span><span class="osc-d">${row.dir === 'in' ? 'IN' : 'OUT'}</span>`
      + `<span class="osc-a">${escapeHtml(row.addr)}</span><span class="snmp-v">${escapeHtml(row.args)}</span><span class="osc-did">${escapeHtml(row.did)}</span></div>`;
  }

  /** Gives what a control here is on the TAP. Why: the card that a resting pointer opens shows it. */
  private apiOf(hovered: Element): ApiTarget | null {
    if (!this.element.contains(hovered)) return null;
    const status = this.status;
    const module = 'OSC';
    const does = 'Open Sound Control on UDP and TCP :9017: every parameter of the tree an OSC address, read, set, fired and followed';
    const key = (hovered as HTMLElement).closest<HTMLElement>('[data-osc]')?.dataset.osc;
    if (key === 'control') return { module, does, control: 'CONTROL', value: status?.control ? 'on' : 'off', range: 'true | false', method: 'POST', path: '/api/osc', body: { control: !status?.control }, read: '/api/osc → control' };
    if (key === 'try') return { module: 'OSC TRY', does, control: 'TRY', value: this.address(), method: 'POST', path: '/api/osc', body: { message: { address: this.address(), args: this.typedArguments() } } };
    if (key === 'list') return { module: 'OSC TRY', does, control: 'LIST', value: this.address(), method: 'POST', path: '/api/osc', body: { message: { address: '/wbs/list', args: [this.address()] } } };
    if (key === 'send') return { module: 'OSC SEND', does: 'A message from the TAP\'s OSC port to a device', control: 'SEND', value: this.address(), method: 'POST', path: '/api/osc', body: { send: { host: '…', port: 8000, address: this.address(), args: [] } } };
    if (key === 'pause' || key === 'clear') return { module: 'OSC MONITOR', does: 'Every OSC message in and out, decoded, five minutes', control: key.toUpperCase(), value: key === 'pause' ? String(this.paused) : '', method: 'POST', path: '/api/osc/monitor', body: key === 'pause' ? { pause: !this.paused } : { clear: true }, read: '/api/osc/monitor → paused' };
    return null;
  }
}

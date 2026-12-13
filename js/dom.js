// KonseyOS: sayfa betikleri için küçük bir DOM. Ağ erişimi yoktur; sonuç yeniden HTML olarak yazılır.
'use strict';
(function (G) {
const BOS = new Set(['br','img','input','meta','link','hr','source','area','base','col','embed','wbr','track','param','!doctype']);
const HAM = new Set(['script','style','textarea','title']);
const BLOK = new Set(['p','div','ul','ol','table','section','article','header','footer','nav','h1','h2','h3','h4','h5','h6','blockquote','form','pre','main','aside','hr','dl','figure']);
const VARLIK = {amp:'&', lt:'<', gt:'>', quot:'"', apos:"'", nbsp:' ', rarr:'\u2192', larr:'\u2190', uarr:'\u2191', darr:'\u2193', times:'\u00d7', deg:'\u00b0', euro:'\u20ac', pound:'\u00a3', trade:'\u2122', copy:'\u00a9', reg:'\u00ae', hellip:'\u2026', mdash:'\u2014', ndash:'\u2013', lsquo:'\u2018', rsquo:'\u2019', ldquo:'\u201c', rdquo:'\u201d', laquo:'\u00ab', raquo:'\u00bb', bull:'\u2022', middot:'\u00b7'};
const coz = s => s.indexOf('&') < 0 ? s : s.replace(/&(#x?[0-9a-fA-F]+|[a-zA-Z]+);/g, (m, a) => {
  if (a[0] === '#') { const n = a[1] === 'x' || a[1] === 'X' ? parseInt(a.slice(2), 16) : parseInt(a.slice(1), 10); return n <= 0x10ffff ? String.fromCodePoint(n) : m; }
  return VARLIK[a] !== undefined ? VARLIK[a] : m;
});
const kacir = s => s.replace(/[<>]|&(?=#|[a-zA-Z]+;)/g, c => c === '<' ? '&lt;' : c === '>' ? '&gt;' : '&amp;');

let belge;
class Olayli {
  addEventListener(t, f) { if (!f) return; const h = this ?? G; const d = h.__d || (h.__d = {}); (d[t] || (d[t] = [])).push(f); }
  removeEventListener(t, f) { const h = this ?? G; const l = h.__d && h.__d[t]; if (l) { const i = l.indexOf(f); if (i >= 0) l.splice(i, 1); } }
  dispatchEvent(e) {
    if (!e.target) e.target = this;
    for (let d = this; d && !e.__dur; d = e.bubbles ? d.parentNode || (d === belge ? G : null) : null) d.__isle(e);
    return !e.defaultPrevented;
  }
  __isle(e) {
    e.currentTarget = this;
    const l = this.__d && this.__d[e.type];
    const cagir = f => { try { return typeof f === 'function' ? f.call(this, e) : f.handleEvent(e); } catch (h) { G.__son_hata = String(h); } };
    if (l) l.slice().forEach(cagir);
    let o = this['on' + e.type];
    // onclick="..." gibi öznitelikler
    if (typeof o !== 'function' && this.__o && this.__o.has('on' + e.type)) {
      try { o = new Function('event', this.__o.get('on' + e.type)); } catch (h) { o = null; }
    }
    if (typeof o === 'function' && cagir(o) === false) e.preventDefault();
  }
}
class Node extends Olayli {
  constructor() { super(); this.parentNode = null; this.childNodes = []; }
  get firstChild() { return this.childNodes[0] || null; }
  get lastChild() { return this.childNodes[this.childNodes.length - 1] || null; }
  get parentElement() { return this.parentNode instanceof Element ? this.parentNode : null; }
  get ownerDocument() { return belge; }
  get isConnected() { let d = this; while (d.parentNode) d = d.parentNode; return d === belge; }
  get nextSibling() { const p = this.parentNode; return p ? p.childNodes[p.childNodes.indexOf(this) + 1] || null : null; }
  get previousSibling() { const p = this.parentNode; return p ? p.childNodes[p.childNodes.indexOf(this) - 1] || null : null; }
  get nextElementSibling() { let n = this.nextSibling; while (n && n.nodeType !== 1) n = n.nextSibling; return n; }
  get previousElementSibling() { let n = this.previousSibling; while (n && n.nodeType !== 1) n = n.previousSibling; return n; }
  get children() { return this.childNodes.filter(c => c.nodeType === 1); }
  get childElementCount() { return this.children.length; }
  get firstElementChild() { return this.children[0] || null; }
  get lastElementChild() { const c = this.children; return c[c.length - 1] || null; }
  hasChildNodes() { return this.childNodes.length > 0; }
  contains(n) { while (n) { if (n === this) return true; n = n.parentNode; } return false; }
  insertBefore(y, ref) {
    if (y.nodeType === 11) { y.childNodes.slice().forEach(c => this.insertBefore(c, ref)); return y; }
    if (y === this || (y.childNodes.length && y.contains(this))) throw new Error('HierarchyRequestError');
    if (y.parentNode) y.parentNode.removeChild(y);
    const i = ref ? this.childNodes.indexOf(ref) : -1;
    if (i < 0) this.childNodes.push(y); else this.childNodes.splice(i, 0, y);
    y.parentNode = this;
    return y;
  }
  appendChild(y) { return this.insertBefore(y, null); }
  removeChild(c) { const i = this.childNodes.indexOf(c); if (i >= 0) { this.childNodes.splice(i, 1); c.parentNode = null; } return c; }
  replaceChild(y, e) { this.insertBefore(y, e); this.removeChild(e); return e; }
  remove() { if (this.parentNode) this.parentNode.removeChild(this); }
  __dugum(a) { return a.map(x => x instanceof Node ? x : new Text(String(x))); }
  append(...a) { this.__dugum(a).forEach(x => this.appendChild(x)); }
  prepend(...a) { const i = this.firstChild; this.__dugum(a).forEach(x => this.insertBefore(x, i)); }
  before(...a) { const p = this.parentNode; if (p) this.__dugum(a).forEach(x => p.insertBefore(x, this)); }
  after(...a) { const p = this.parentNode; if (p) { const s = this.nextSibling; this.__dugum(a).forEach(x => p.insertBefore(x, s)); } }
  replaceWith(...a) { this.before(...a); this.remove(); }
  replaceChildren(...a) { this.childNodes.forEach(c => c.parentNode = null); this.childNodes = []; this.append(...a); }
  get textContent() { return this.childNodes.map(c => c.nodeType === 8 ? '' : c.textContent).join(''); }
  set textContent(v) { this.replaceChildren(); if (v !== null && v !== undefined && v !== '') this.appendChild(new Text(String(v))); }
  __gez(f) { for (const c of this.childNodes) if (c.nodeType === 1) { if (f(c) === false || c.__gez(f) === false) return false; } return true; }
  querySelectorAll(s) { const z = secici(s), v = []; this.__gez(e => { if (uyar(e, z)) v.push(e); }); return v; }
  querySelector(s) { const z = secici(s); let r = null; this.__gez(e => { if (uyar(e, z)) { r = e; return false; } }); return r; }
  getElementsByTagName(a) { a = a.toLowerCase(); const v = []; this.__gez(e => { if (a === '*' || e.localName === a) v.push(e); }); return v; }
  getElementsByClassName(a) { const s = a.split(/\s+/).filter(Boolean), v = []; this.__gez(e => { const k = e.__siniflar(); if (s.every(x => k.includes(x))) v.push(e); }); return v; }
}
class Text extends Node {
  constructor(d) { super(); this.data = d; }
  get nodeType() { return 3; }
  get nodeName() { return '#text'; }
  get nodeValue() { return this.data; }
  set nodeValue(v) { this.data = String(v); }
  get textContent() { return this.data; }
  set textContent(v) { this.data = String(v); }
  cloneNode() { return new Text(this.data); }
}
class Comment extends Text { get nodeType() { return 8; } cloneNode() { return new Comment(this.data); } }
class Parca extends Node { get nodeType() { return 11; } }

const tire = a => a.replace(/[A-Z]/g, c => '-' + c.toLowerCase());
function stilNesnesi(e) {
  const oku = () => { const m = new Map(); for (const p of (e.getAttribute('style') || '').split(';')) { const i = p.indexOf(':'); if (i > 0) m.set(p.slice(0, i).trim(), p.slice(i + 1).trim()); } return m; };
  const yaz = m => e.setAttribute('style', [...m].map(x => x.join(':')).join(';'));
  const koy = (a, v) => { const m = oku(); if (v === '' || v === null || v === undefined) m.delete(a); else m.set(a, String(v)); yaz(m); };
  return new Proxy({}, {
    get(_, a) {
      if (a === 'setProperty') return koy;
      if (a === 'removeProperty') return x => koy(x, '');
      if (a === 'getPropertyValue') return x => oku().get(x) || '';
      if (a === 'cssText') return e.getAttribute('style') || '';
      return typeof a === 'string' ? oku().get(tire(a)) || '' : undefined;
    },
    set(_, a, v) { if (a === 'cssText') e.setAttribute('style', String(v)); else koy(tire(a), v); return true; }
  });
}
class Element extends Node {
  constructor(a) { super(); this.localName = a; this.__o = new Map(); }
  get nodeType() { return 1; }
  get tagName() { return this.localName.toUpperCase(); }
  get nodeName() { return this.tagName; }
  getAttribute(a) { const v = this.__o.get(String(a).toLowerCase()); return v === undefined ? null : v; }
  setAttribute(a, v) { this.__o.set(String(a).toLowerCase(), String(v)); }
  hasAttribute(a) { return this.__o.has(String(a).toLowerCase()); }
  removeAttribute(a) { this.__o.delete(String(a).toLowerCase()); }
  toggleAttribute(a, z) { const v = z === undefined ? !this.hasAttribute(a) : !!z; if (v) this.setAttribute(a, ''); else this.removeAttribute(a); return v; }
  setAttributeNS(_, a, v) { this.setAttribute(a, v); }
  get attributes() { return [...this.__o].map(([name, value]) => ({ name, value })); }
  get id() { return this.getAttribute('id') || ''; }
  set id(v) { this.setAttribute('id', v); }
  get className() { return this.getAttribute('class') || ''; }
  set className(v) { this.setAttribute('class', v); }
  __siniflar() { return this.className.split(/\s+/).filter(Boolean); }
  get classList() {
    const e = this, yaz = l => e.setAttribute('class', l.join(' '));
    return {
      add(...a) { const l = e.__siniflar(); a.forEach(x => { if (!l.includes(x)) l.push(x); }); yaz(l); },
      remove(...a) { yaz(e.__siniflar().filter(x => !a.includes(x))); },
      contains(a) { return e.__siniflar().includes(a); },
      toggle(a, z) { const v = z === undefined ? !this.contains(a) : !!z; v ? this.add(a) : this.remove(a); return v; },
      replace(a, b) { if (!this.contains(a)) return false; yaz(e.__siniflar().map(x => x === a ? b : x)); return true; },
      forEach(f) { e.__siniflar().forEach(f); },
      item(i) { return e.__siniflar()[i] || null; },
      get length() { return e.__siniflar().length; }
    };
  }
  get style() { return this.__stil || (this.__stil = stilNesnesi(this)); }
  set style(v) { this.setAttribute('style', v); }
  get dataset() {
    const e = this;
    return new Proxy({}, {
      get(_, a) { const v = e.getAttribute('data-' + tire(String(a))); return v === null ? undefined : v; },
      set(_, a, v) { e.setAttribute('data-' + tire(String(a)), v); return true; },
      has(_, a) { return e.hasAttribute('data-' + tire(String(a))); },
      ownKeys() { return [...e.__o.keys()].filter(k => k.startsWith('data-')).map(k => k.slice(5).replace(/-([a-z])/g, (_, c) => c.toUpperCase())); },
      getOwnPropertyDescriptor() { return { enumerable: true, configurable: true }; }
    });
  }
  get innerHTML() { return this.childNodes.map(yazdir).join(''); }
  set innerHTML(v) { this.replaceChildren(); ayristir(String(v), this); }
  get outerHTML() { return yazdir(this); }
  set outerHTML(v) { const p = new Parca(); ayristir(String(v), p); this.replaceWith(...p.childNodes.slice()); }
  insertAdjacentHTML(y, v) { const p = new Parca(); ayristir(String(v), p); this.__komsu(y, p); }
  insertAdjacentElement(y, e) { this.__komsu(y, e); return e; }
  insertAdjacentText(y, v) { this.__komsu(y, new Text(String(v))); }
  __komsu(y, n) {
    y = y.toLowerCase();
    if (y === 'beforeend') this.appendChild(n);
    else if (y === 'afterbegin') this.insertBefore(n, this.firstChild);
    else if (this.parentNode) this.parentNode.insertBefore(n, y === 'beforebegin' ? this : this.nextSibling);
  }
  get innerText() { return this.textContent; }
  set innerText(v) { this.textContent = v; }
  matches(s) { return uyar(this, secici(s)); }
  closest(s) { const z = secici(s); let e = this; while (e instanceof Element) { if (uyar(e, z)) return e; e = e.parentNode; } return null; }
  cloneNode(derin) { const e = new Element(this.localName); e.__o = new Map(this.__o); if (derin) this.childNodes.forEach(c => e.appendChild(c.cloneNode(true))); return e; }
  getBoundingClientRect() { return { x: 0, y: 0, top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0 }; }
  get offsetWidth() { return 0; } get offsetHeight() { return 0; } get offsetTop() { return 0; } get offsetLeft() { return 0; }
  get clientWidth() { return 0; } get clientHeight() { return 0; } get scrollWidth() { return 0; } get scrollHeight() { return 0; }
  focus() {} blur() {} scrollIntoView() {} scrollTo() {} animate() { return { finished: Promise.resolve(), cancel() {} }; }
  click() { this.dispatchEvent(new Olay('click', { bubbles: true })); }
  getContext(tur) {
    if (tur !== '2d') return null;
    if (this.__c) return this.__c;
    const bos = () => {};
    const veri = () => ({ data: new Uint8ClampedArray(4), width: 1, height: 1 });
    const h = { canvas: this, measureText: () => ({ width: 0 }), getImageData: veri, createImageData: veri,
      createLinearGradient: () => ({ addColorStop: bos }), createRadialGradient: () => ({ addColorStop: bos }),
      createPattern: () => null, getLineDash: () => [] };
    return this.__c = new Proxy(h, { get: (o, k) => k in o ? o[k] : bos });
  }
  play() { return Promise.resolve(); } pause() {} load() {}
}
// yansıtılan öznitelikler
for (const a of ['href','src','alt','title','type','name','value','rel','lang','dir','action','method','target','placeholder','content','width','height','srcset','htmlFor','role'])
  Object.defineProperty(Element.prototype, a, { get() { return this.getAttribute(a === 'htmlFor' ? 'for' : a) || ''; }, set(v) { this.setAttribute(a === 'htmlFor' ? 'for' : a, v); }, configurable: true });
for (const a of ['hidden','disabled','checked','selected','open','required','async','defer'])
  Object.defineProperty(Element.prototype, a, { get() { return this.hasAttribute(a); }, set(v) { this.toggleAttribute(a, !!v); }, configurable: true });

function yazdir(n) {
  if (n.nodeType === 3) return n.parentNode && HAM.has(n.parentNode.localName) ? n.data : kacir(n.data);
  if (n.nodeType === 8) return '';
  if (n.nodeType !== 1) return n.childNodes.map(yazdir).join('');
  let s = '<' + n.localName;
  for (const [a, v] of n.__o) s += v === '' ? ' ' + a : ' ' + a + '="' + v.replace(/&(?=#|[a-zA-Z]+;)/g, '&amp;').replace(/"/g, '&quot;') + '"';
  s += '>';
  if (BOS.has(n.localName)) return s;
  return s + n.childNodes.map(yazdir).join('') + '</' + n.localName + '>';
}

function ayristir(h, kok) {
  const yigin = [kok];
  const ust = () => yigin[yigin.length - 1];
  const etiket = /<(!--[\s\S]*?(?:-->|$)|![^>]*>|\/?[a-zA-Z][^\s\/>]*(?:[^>"']|"[^"]*"|'[^']*'|["'])*>)/g;
  const oz = /([^\s"'=<>\/]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+)))?/g;
  let son = 0, m;
  const metin = t => { if (t) { const x = new Text(coz(t)); x.parentNode = ust(); ust().childNodes.push(x); } };
  while ((m = etiket.exec(h))) {
    metin(h.slice(son, m.index));
    son = etiket.lastIndex;
    let t = m[1];
    if (t[0] === '!') continue;
    const kapanis = t[0] === '/';
    const am = /^\/?([^\s\/>]+)/.exec(t);
    const ad = am[1].toLowerCase();
    if (kapanis) {
      for (let i = yigin.length - 1; i > 0; i--) if (yigin[i].localName === ad) { yigin.length = i; break; }
      continue;
    }
    if (BLOK.has(ad) && ust().localName === 'p') yigin.pop();
    if ((ad === 'li' || ad === 'tr' || ad === 'td' || ad === 'th' || ad === 'option') && ust().localName === ad) yigin.pop();
    const e = new Element(ad);
    const govde = t.slice(am[0].length, -1);
    oz.lastIndex = 0;
    let o;
    while ((o = oz.exec(govde))) { const a = o[1].toLowerCase(); if (!e.__o.has(a)) e.__o.set(a, coz(o[2] !== undefined ? o[2] : o[3] !== undefined ? o[3] : o[4] !== undefined ? o[4] : '')); }
    e.parentNode = ust();
    ust().childNodes.push(e);
    if (HAM.has(ad)) {
      const re = new RegExp('</' + ad, 'ig');
      re.lastIndex = son;
      const k = re.exec(h);
      const bit = k ? k.index : h.length;
      const ic = h.slice(son, bit);
      if (ic) { const x = new Text(ad === 'script' || ad === 'style' ? ic : coz(ic)); x.parentNode = e; e.childNodes.push(x); }
      const kap = k ? h.indexOf('>', bit) + 1 : h.length;
      son = etiket.lastIndex = kap > 0 ? kap : h.length;
    } else if (!BOS.has(ad) && !govde.endsWith('/') && yigin.length < 200) {
      yigin.push(e);
    }
  }
  metin(h.slice(son));
}

const onbellek = new Map();
function secici(s) {
  let z = onbellek.get(s);
  if (z) return z;
  z = [];
  for (const tek of String(s).split(/,(?![^\[(]*[\])])/)) {
    const parcalar = tek.trim().match(/(?:\[[^\]]*\]|:[a-z-]+\([^)]*\)|[^\s>+~\[])+|[>+~]/gi);
    if (!parcalar) continue;
    const zincir = [];
    let bag = ' ';
    for (const p of parcalar) {
      if (p === '>' || p === '+' || p === '~') { bag = p; continue; }
      const b = { ad: null, id: null, sinif: [], oz: [], degil: null, sahte: [], bag };
      const re = /\[\s*([^\]=~^$*|\s]+)\s*(?:([~^$*|]?=)\s*(?:"([^"]*)"|'([^']*)'|([^\]\s]*)))?[^\]]*\]|:([a-z-]+)(?:\(([^)]*)\))?|([#.]?)((?:\\.|[\w -￿-])+|\*)/gi;
      let m;
      while ((m = re.exec(p))) {
        if (m[1]) b.oz.push([m[1].toLowerCase(), m[2], m[3] !== undefined ? m[3] : m[4] !== undefined ? m[4] : m[5]]);
        else if (m[6]) { if (m[6] === 'not') b.degil = secici(m[7]); else b.sahte.push(m[6]); }
        else { const ad = m[9].replace(/\\/g, ''); if (m[8] === '#') b.id = ad; else if (m[8] === '.') b.sinif.push(ad); else if (ad !== '*') b.ad = ad.toLowerCase(); }
      }
      zincir.push(b);
      bag = ' ';
    }
    z.push(zincir);
  }
  onbellek.set(s, z);
  return z;
}
function bilesik(e, b) {
  if (!(e instanceof Element)) return false;
  if (b.ad && e.localName !== b.ad) return false;
  if (b.id && e.id !== b.id) return false;
  if (b.sinif.length) { const k = e.__siniflar(); if (!b.sinif.every(x => k.includes(x))) return false; }
  for (const [a, i, v] of b.oz) {
    const d = e.getAttribute(a);
    if (d === null) return false;
    if (i === '=' && d !== v) return false;
    if (i === '^=' && !d.startsWith(v)) return false;
    if (i === '$=' && !d.endsWith(v)) return false;
    if (i === '*=' && !d.includes(v)) return false;
    if (i === '~=' && !d.split(/\s+/).includes(v)) return false;
    if (i === '|=' && d !== v && !d.startsWith(v + '-')) return false;
  }
  if (b.degil && uyar(e, b.degil)) return false;
  for (const s of b.sahte) {
    if (s === 'first-child') { if (e.previousElementSibling) return false; }
    else if (s === 'last-child') { if (e.nextElementSibling) return false; }
    else if (s === 'checked') { if (!e.hasAttribute('checked')) return false; }
    else if (s === 'root') { if (e !== belge.documentElement) return false; }
    else return false;
  }
  return true;
}
function zincirUyar(e, z, i) {
  if (!bilesik(e, z[i])) return false;
  if (i === 0) return true;
  const bag = z[i].bag;
  if (bag === '>') return e.parentNode instanceof Element && zincirUyar(e.parentNode, z, i - 1);
  if (bag === '+') { const k = e.previousElementSibling; return !!k && zincirUyar(k, z, i - 1); }
  if (bag === '~') { for (let k = e.previousElementSibling; k; k = k.previousElementSibling) if (zincirUyar(k, z, i - 1)) return true; return false; }
  for (let p = e.parentNode; p instanceof Element; p = p.parentNode) if (zincirUyar(p, z, i - 1)) return true;
  return false;
}
const uyar = (e, z) => z.some(c => c.length && zincirUyar(e, c, c.length - 1));

class Document extends Node {
  get nodeType() { return 9; }
  get documentElement() { return this.childNodes.find(c => c.localName === 'html') || this.childNodes.find(c => c.nodeType === 1) || null; }
  get head() { return this.querySelector('head') || this.documentElement; }
  get body() { return this.querySelector('body') || this.documentElement; }
  get title() { const t = this.querySelector('title'); return t ? t.textContent : ''; }
  set title(v) { let t = this.querySelector('title'); if (!t) { t = new Element('title'); this.head.appendChild(t); } t.textContent = v; }
  createElement(a) { return new Element(String(a).toLowerCase()); }
  createElementNS(_, a) { return this.createElement(a); }
  createTextNode(t) { return new Text(String(t)); }
  createComment(t) { return new Comment(String(t)); }
  createDocumentFragment() { return new Parca(); }
  createEvent() { return new Olay(''); }
  getElementById(id) { let r = null; this.__gez(e => { if (e.__o.get('id') === String(id)) { r = e; return false; } }); return r; }
  getElementsByName(a) { return this.querySelectorAll('[name="' + a + '"]'); }
  importNode(n, d) { return n.cloneNode(d); }
  write(...a) {
    const p = new Parca();
    ayristir(a.join(''), p);
    const s = this.currentScript;
    if (s && s.parentNode) s.before(...p.childNodes.slice()); else this.body.append(...p.childNodes.slice());
  }
  writeln(...a) { this.write(...a, '\n'); }
  get forms() { return this.getElementsByTagName('form'); }
  get images() { return this.getElementsByTagName('img'); }
  get links() { return this.querySelectorAll('a[href]'); }
  get scripts() { return this.getElementsByTagName('script'); }
  get activeElement() { return this.body; }
  execCommand() { return false; }
}

class Olay {
  constructor(tur, a) { this.type = tur; this.bubbles = !!(a && a.bubbles); this.detail = a && a.detail; this.defaultPrevented = false; }
  preventDefault() { this.defaultPrevented = true; }
  stopPropagation() { this.__dur = true; } stopImmediatePropagation() { this.__dur = true; }
  initEvent(t) { this.type = t; }
}

class Depo {
  constructor() { this.__m = new Map(); }
  getItem(a) { const v = this.__m.get(String(a)); return v === undefined ? null : v; }
  setItem(a, v) { if (this.__m.size < 1000) this.__m.set(String(a), String(v)); }
  removeItem(a) { this.__m.delete(String(a)); }
  clear() { this.__m.clear(); }
  key(i) { return [...this.__m.keys()][i] || null; }
  get length() { return this.__m.size; }
}

function adresCoz(u, taban) {
  u = String(u);
  if (/^[a-z][a-z0-9+.-]*:/i.test(u)) return u;
  const m = /^([a-z]+:)\/\/([^\/?#]*)([^?#]*)/i.exec(taban || '');
  if (!m) return u;
  if (u.startsWith('//')) return m[1] + u;
  if (u.startsWith('/')) return m[1] + '//' + m[2] + u;
  if (u.startsWith('?') || u.startsWith('#')) return m[1] + '//' + m[2] + (m[3] || '/') + u;
  const yol = (m[3].replace(/[^\/]*$/, '') || '/') + u;
  const v = [];
  for (const p of yol.split('/')) { if (p === '..') v.pop(); else if (p !== '.') v.push(p); }
  let s = v.join('/');
  if (!s.startsWith('/')) s = '/' + s;
  return m[1] + '//' + m[2] + s;
}
class URLSearchParams {
  constructor(s) {
    this.__l = [];
    const c = x => { try { return decodeURIComponent(x.replace(/\+/g, ' ')); } catch (e) { return x; } };
    if (typeof s === 'string') for (const p of s.replace(/^\?/, '').split('&')) { if (!p) continue; const i = p.indexOf('='); this.__l.push(i < 0 ? [c(p), ''] : [c(p.slice(0, i)), c(p.slice(i + 1))]); }
    else if (s) for (const a of Object.keys(s)) this.__l.push([a, String(s[a])]);
  }
  get(a) { const x = this.__l.find(p => p[0] === a); return x ? x[1] : null; }
  getAll(a) { return this.__l.filter(p => p[0] === a).map(p => p[1]); }
  has(a) { return this.__l.some(p => p[0] === a); }
  set(a, v) { this.delete(a); this.__l.push([a, String(v)]); }
  append(a, v) { this.__l.push([a, String(v)]); }
  delete(a) { this.__l = this.__l.filter(p => p[0] !== a); }
  forEach(f) { this.__l.forEach(p => f(p[1], p[0], this)); }
  entries() { return this.__l[Symbol.iterator](); }
  [Symbol.iterator]() { return this.entries(); }
  toString() { return this.__l.map(p => encodeURIComponent(p[0]) + '=' + encodeURIComponent(p[1])).join('&'); }
}
class URL {
  constructor(u, taban) {
    const tam = adresCoz(u, taban === undefined ? undefined : String(taban));
    const m = /^([a-z][a-z0-9+.-]*:)(?:\/\/([^\/?#]*))?([^?#]*)(\?[^#]*)?(#.*)?$/i.exec(tam);
    if (!m) throw new TypeError('Invalid URL');
    this.protocol = m[1]; this.host = m[2] || ''; this.hostname = this.host.replace(/:\d+$/, ''); this.port = (/:(\d+)$/.exec(this.host) || [, ''])[1];
    this.pathname = m[3] || '/'; this.search = m[4] || ''; this.hash = m[5] || '';
    this.searchParams = new URLSearchParams(this.search);
    this.origin = this.protocol + '//' + this.host;
    this.href = tam;
  }
  toString() { return this.href; }
}

let sayac = 1;
const kuyruk = new Map();
let saat = 0;
// animasyonlar Date.now ile ilerler: sanal saat ona da eklenir
const gercekSimdi = Date.now;
Date.now = () => gercekSimdi() + saat;
const kur = (f, ms, tekrar, a = []) => { const n = sayac++; if (kuyruk.size < 500) kuyruk.set(n, { f, zaman: saat + Math.max(+ms || 0, 1), aralik: tekrar ? Math.max(+ms || 0, 16) : 0, a }); return n; };

class Gozlemci {
  constructor(f) { this.f = f; this.hedef = new Set(); }
  observe(e) { this.hedef.add(e); }
  unobserve(e) { this.hedef.delete(e); }
  disconnect() { this.hedef.clear(); }
  takeRecords() { return []; }
}
// her öğe "görünür" sayılır: kaydırınca yüklenen içerik ilk anda açılır
class IntersectionObserver extends Gozlemci {
  observe(e) {
    super.observe(e);
    kur(() => { if (this.hedef.has(e)) this.f([{ isIntersecting: true, intersectionRatio: 1, target: e, boundingClientRect: e.getBoundingClientRect() }], this); }, 1);
  }
}
class YokSayan { constructor() {} observe() {} unobserve() {} disconnect() {} takeRecords() { return []; } }

const yanitlar = new Map(), istekler = new Set();
let gidilecek = null, ilkAdres = '';
const istekAdresi = g => adresCoz(g && g.url ? g.url : g, ilkAdres);
const icerikTuru = y => /^\s*[\[{]/.test(y) ? 'application/json' : 'text/html';
function yanitNesnesi(u, y) {
  return { ok: true, status: 200, statusText: 'OK', url: u, redirected: false, type: 'basic',
    headers: { get: a => /content-type/i.test(a) ? icerikTuru(y) : null, has: () => false },
    text: () => Promise.resolve(y), json: () => new Promise((t, r) => { try { t(JSON.parse(y)); } catch (h) { r(h); } }),
    clone() { return yanitNesnesi(u, y); } };
}
const pencere = G;
Object.setPrototypeOf(G, new Olayli());
belge = new Document();
Object.assign(G, {
  window: G, self: G, top: G, parent: G, frames: G, globalThis: G, document: belge,
  Node, Element, HTMLElement: Element, Text, Document, DocumentFragment: Parca, Event: Olay, CustomEvent: Olay,
  MouseEvent: Olay, KeyboardEvent: Olay, URL, URLSearchParams, IntersectionObserver,
  MutationObserver: YokSayan, ResizeObserver: YokSayan, PerformanceObserver: YokSayan,
  localStorage: new Depo(), sessionStorage: new Depo(),
  innerWidth: 1200, innerHeight: 800, outerWidth: 1200, outerHeight: 800, devicePixelRatio: 1,
  scrollX: 0, scrollY: 0, pageXOffset: 0, pageYOffset: 0,
  screen: { width: 1200, height: 800, availWidth: 1200, availHeight: 800, colorDepth: 24 },
  navigator: { userAgent: 'Mozilla/5.0 (Windows NT 10.0; rv:128.0) Gecko/20100101 Firefox/128.0', language: 'en-US', languages: ['en-US', 'en'], platform: 'Win32', cookieEnabled: false, onLine: true, vendor: '', hardwareConcurrency: 2, maxTouchPoints: 0, webdriver: false, sendBeacon: () => false },
  history: { length: 1, state: null, pushState() {}, replaceState() {}, back() {}, forward() {}, go() {} },
  performance: { now: () => saat, timing: { navigationStart: 0 }, mark() {}, measure() {}, getEntriesByType: () => [] },
  setTimeout: (f, ms, ...a) => kur(f, ms, false, a),
  setInterval: (f, ms, ...a) => kur(f, ms, true, a),
  setImmediate: (f, ...a) => kur(f, 0, false, a),
  clearTimeout: n => { kuyruk.delete(n); }, clearInterval: n => { kuyruk.delete(n); },
  requestAnimationFrame: f => kur(() => f(saat), 16, false, []), cancelAnimationFrame: n => { kuyruk.delete(n); },
  requestIdleCallback: f => kur(() => f({ didTimeout: false, timeRemaining: () => 10 }), 1, false, []),
  queueMicrotask: f => { Promise.resolve().then(f); },
  matchMedia: q => {
    const n = /min-width:\s*(\d+)/.exec(q), x = /max-width:\s*(\d+)/.exec(q);
    const uyar = !/dark|reduce|print|coarse/.test(q) && (!n || +n[1] <= 1200) && (!x || +x[1] >= 1200);
    return { matches: uyar, media: q, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} };
  },
  getComputedStyle: e => e.style,
  getSelection: () => ({ toString: () => '', removeAllRanges() {}, addRange() {} }),
  scroll() {}, scrollTo() {}, scrollBy() {}, focus() {}, blur() {}, open: () => null, close() {}, print() {}, stop() {},
  alert() {}, confirm: () => false, prompt: () => null, postMessage() {},
  fetch: (g, a) => {
    const u = istekAdresi(g);
    const yontem = String((a && a.method) || (g && g.method) || 'GET').toUpperCase();
    if (yontem !== 'GET') return Promise.reject(new TypeError('NetworkError'));
    const y = yanitlar.get(u);
    if (y === undefined) { istekler.add(u); return new Promise(() => {}); }
    if (y === null) return Promise.reject(new TypeError('NetworkError'));
    return Promise.resolve(yanitNesnesi(u, y));
  },
  XMLHttpRequest: class extends Olayli {
    open(y, u) { this.__y = String(y).toUpperCase(); this.__u = istekAdresi(u); this.readyState = 1; }
    setRequestHeader() {} overrideMimeType() {} abort() {}
    getResponseHeader(a) { const y = yanitlar.get(this.__u); return y != null && /content-type/i.test(a) ? icerikTuru(y) : null; }
    getAllResponseHeaders() { const y = yanitlar.get(this.__u); return y != null ? 'content-type: ' + icerikTuru(y) + '\r\n' : ''; }
    send() {
      const y = this.__y === 'GET' ? yanitlar.get(this.__u) : null;
      if (y === undefined) { istekler.add(this.__u); return; }
      kur(() => {
        this.readyState = 4; this.status = y === null ? 0 : 200; this.statusText = y === null ? '' : 'OK';
        this.responseText = y === null ? '' : y; this.responseURL = this.__u;
        this.response = this.responseType === 'json' ? (() => { try { return JSON.parse(y); } catch (h) { return null; } })() : this.responseText;
        this.dispatchEvent(new Olay('readystatechange'));
        this.dispatchEvent(new Olay(y === null ? 'error' : 'load'));
        this.dispatchEvent(new Olay('loadend'));
      }, 1);
    }
  },
  WebSocket: class { constructor() { throw new Error('WebSocket yok'); } },
  Image: function () { return new Element('img'); },
  crypto: { getRandomValues: a => { for (let i = 0; i < a.length; i++) a[i] = Math.floor(Math.random() * 4294967296); return a; }, randomUUID: () => 'xxxxxxxx-xxxx-4xxx-8xxx-xxxxxxxxxxxx'.replace(/x/g, () => (Math.random() * 16 | 0).toString(16)) },
  console: { log() {}, warn() {}, error() {}, info() {}, debug() {}, trace() {}, group() {}, groupEnd() {}, table() {}, time() {}, timeEnd() {}, assert() {} }
});

let betikler = [];
G.__kur = function () {
  ayristir(G.__html, belge);
  delete G.__html;
  belge.__gez(e => { e.__o.delete('data-konsey-tik'); });
  const u = new URL(G.__adres);
  ilkAdres = u.href;
  const git = x => { gidilecek = adresCoz(x, ilkAdres); };
  const konum = { get href() { return u.href; }, set href(v) { git(v); }, protocol: u.protocol, host: u.host, hostname: u.hostname, port: u.port, pathname: u.pathname, search: u.search, hash: u.hash, origin: u.origin,
    assign: git, replace: git, reload() {}, toString() { return this.href; } };
  let hedef = konum;
  Object.defineProperty(G, 'location', { get: () => hedef, set: v => { hedef.href = String(v); }, configurable: true });
  belge.location = konum; belge.URL = u.href; belge.baseURI = u.href; belge.referrer = ''; belge.cookie = '';
  belge.readyState = 'loading'; belge.visibilityState = 'visible'; belge.hidden = false; belge.defaultView = G; belge.characterSet = 'UTF-8';
  // çalıştırılacak betikler: motorun aldığı sırayla aynı süzgeç (bkz. çekirdek `betikler`)
  betikler = belge.getElementsByTagName('script').filter(s => /^(|text\/javascript|application\/javascript)$/i.test(s.getAttribute('type') || ''));
};
G.__betik_basla = i => { belge.currentScript = betikler[i] || null; };
G.__olaylar = () => {
  belge.currentScript = null;
  belge.readyState = 'interactive';
  belge.dispatchEvent(new Olay('readystatechange'));
  belge.dispatchEvent(new Olay('DOMContentLoaded'));
  pencere.dispatchEvent(new Olay('DOMContentLoaded'));
  belge.readyState = 'complete';
  belge.dispatchEvent(new Olay('readystatechange'));
  pencere.dispatchEvent(new Olay('load'));
  pencere.dispatchEvent(new Olay('pageshow'));
};
// sanal saat: 3 saniyelik zamanlayıcılar bekletmeden işletilir
G.__zamanlayici = () => {
  let en = null, no = 0;
  for (const [n, z] of kuyruk) if (!en || z.zaman < en.zaman) { en = z; no = n; }
  if (!en || en.zaman > 3000) return false;
  saat = en.zaman;
  if (en.aralik) en.zaman += en.aralik; else kuyruk.delete(no);
  try { if (typeof en.f === 'function') en.f(...en.a); else (0, eval)(String(en.f)); } catch (h) { G.__son_hata = String(h); }
  return true;
};
G.__yanit = (u, y) => { yanitlar.set(u, y[0] === '1' ? y.slice(1) : null); };
const hepsi = () => { const v = []; belge.__gez(e => { v.push(e); }); return v; };
const gercekBag = e => e.localName === 'a' && !/^\s*(#|javascript:|$)/i.test(e.getAttribute('href') || '#');
function tiklanabilir(e, genel) {
  if (e.localName === 'html' || e.localName === 'body' || gercekBag(e)) return false;
  if ((e.__d && e.__d.click && e.__d.click.length) || e.__o.has('onclick') || typeof e.onclick === 'function') return true;
  // olayı üst öğe ya da belge dinliyorsa düğme görünümlü öğeler
  return genel && (e.localName === 'button' || e.getAttribute('role') === 'button' || e.localName === 'summary'
    || (e.localName === 'a' && e.hasAttribute('href')) || e.localName === 'input' && /^(button|reset)$/i.test(e.type));
}
G.__tikla = no => {
  const e = hepsi()[+no];
  if (!e) return;
  if (e.dispatchEvent(new Olay('click', { bubbles: true }))) {
    if (e.localName === 'summary' && e.parentElement) e.parentElement.toggleAttribute('open');
    else if (gercekBag(e)) gidilecek = adresCoz(e.getAttribute('href'), ilkAdres);
  }
};
G.__yaz = () => {
  const dinler = d => !!(d && d.__d && d.__d.click && d.__d.click.length);
  const tumu = hepsi();
  const genelde = dinler(belge) || dinler(G) || dinler(belge.body) || dinler(belge.documentElement);
  const isaretli = [];
  tumu.forEach((e, i) => {
    e.__o.delete('data-konsey-tik');
    let genel = genelde;
    for (let p = e.parentNode; !genel && p && p !== belge; p = p.parentNode) genel = dinler(p);
    if (tiklanabilir(e, genel) || e.localName === 'summary') isaretli.push([e, i]);
  });
  isaretli.forEach(([e, i]) => e.__o.set('data-konsey-tik', String(i)));
  let bas = '';
  for (const u of istekler) bas += '\u0001istek ' + u.replace(/\s/g, '%20') + '\n';
  if (gidilecek) bas += '\u0001git ' + gidilecek.replace(/\s/g, '%20') + '\n';
  return bas + belge.childNodes.map(yazdir).join('');
};
})(globalThis);

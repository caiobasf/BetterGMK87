"use strict";

/* ---------- Language ---------- */

const PT = {
  "nav.screen": "Tela",
  "nav.features": "Recursos",
  "nav.install": "Instalar",
  "nav.lang": "Switch to English",
  "nav.theme": "Alternar entre creme e preto",
  "hero.title": "Seu GMK87, do seu jeito.",
  "hero.lead": "Um app gratuito para Windows que cuida das luzes, das teclas e da tela do Zuoya GMK87, no lugar do programa do fabricante.",
  "get.button": "Baixar para Windows",
  "get.note": "Windows 10 ou 11, sem precisar de administrador",
  "get.other": "O BetterGMK87 só funciona no Windows. Abra esta página no computador em que você usa o teclado.",
  "board.label": "O GMK87 com as luzes acesas e um relógio na tela",
  "fx.wave": "Onda com degradê",
  "fx.equalizer": "Equalizador",
  "fx.breathing": "Respiração",
  "fx.solid": "Cor única",
  "fx.off": "Apagado",
  "screen.title": "Uma tela pequena com muito para mostrar",
  "screen.lead": "Relógios, GIFs, fotos, a música que está tocando ou o que o Claude Code está fazendo. Escolha uma e veja também no teclado.",
  "memory.title": "Troca em cerca de 0,1 s",
  "memory.text": "O teclado tem espaço para 90 quadros e só conhece duas imagens. O app guarda todas as suas telas em sequência e só diz ao teclado onde começar, sem enviar nada de novo. Clique numa tela:",
  "feat.title": "Tudo num app só",
  "feat.shot": "A página Iluminação do app, com o teclado, os efeitos e a roda de cores",
  "feat.light.t": "Iluminação",
  "feat.light.d": "Empilhe efeitos em camadas, cada uma com sua opacidade e velocidade. Faça uma onda com as suas cores, pinte tecla por tecla ou deixe as luzes seguirem o som do computador.",
  "feat.keys.t": "Teclas e macros",
  "feat.keys.d": "Mude o que qualquer tecla e o botão giratório fazem, com e sem Fn. Guarde até 16 macros de texto e salve cada configuração como um perfil.",
  "feat.screens.t": "Imagens e GIFs",
  "feat.screens.d": "Arraste arquivos GIF, PNG, JPG ou BMP. Aproxime, gire, encurte, ponha bordas, ajuste as cores e troque entre eles com um atalho.",
  "feat.clock.t": "Relógios",
  "feat.clock.d": "Oito visuais que ficam no teclado e cinco ao vivo, com segundos, processador e memória. A hora acompanha o seu PC.",
  "feat.hooks.t": "Hooks",
  "feat.hooks.d": "Veja quando o Claude Code está trabalhando ou esperando você, com doze personagens animados do Clawd, quanto resta dos seus limites ou a música que está tocando no Spotify.",
  "feat.extras.t": "Extras",
  "feat.extras.d": "Um teste de teclas, um teste de digitação com seus recordes e o GMblocK, um jogo de blocos caindo que você joga na tela do próprio teclado. O DOOM também roda nela, com a sua cópia do jogo.",
  "feat.firmware": "Alguns recursos precisam do firmware do projeto, que é opcional e experimental: os visuais que ficam no teclado, as telas ao vivo, o jogo, as luzes que seguem o som, os efeitos em camadas ou com degradê próprio e o uso da tela pelo receptor 2.4 GHz. O app avisa quais são. O resto funciona com o firmware original (até a V0105), pelo cabo USB.",
  "install.title": "Instale em um minuto",
  "install.1": "<b>Baixe e abra o instalador.</b> Ele instala só para o seu usuário e vem com desinstalador.",
  "install.2": "<b>Se o Windows mostrar um aviso,</b> clique em “Mais informações” e depois em “Executar assim mesmo”. Ele aparece porque o instalador não tem uma assinatura digital paga.",
  "install.3": "<b>Feche o programa do fabricante</b> e ligue o teclado pelo cabo USB.",
  "install.portable": "Versão portátil, sem instalar",
  "install.sums": "Somas SHA-256",
  "install.all": "Todas as versões",
  "know.images.t": "Enviar imagens apaga as que estão no teclado",
  "know.images.d": "O teclado não deixa ler as imagens de volta, então guarde seus arquivos. Trocar entre telas já enviadas não apaga nada.",
  "know.privacy.t": "Nada é coletado automaticamente",
  "know.privacy.d": "O projeto não tem servidor. Uma vez por dia o app pergunta ao GitHub se há versão nova, e dá para desligar isso. Os relatórios de falha são opcionais, e você lê cada um antes de enviar.",
  "know.firmware.t": "Gravar firmware tem risco",
  "know.firmware.d": "O app funciona sem isso. O firmware do projeto é experimental, e uma gravação ruim pode inutilizar o teclado.",
  "know.build.t": "Compilar a partir do código",
  "know.build.d": "Você precisa do Rust estável e do Visual Studio Build Tools (C++ e Windows SDK). A última linha abre o app com um teclado simulado, que o app também oferece quando não há nenhum conectado.",
  "foot.text": "O BetterGMK87 é um projeto independente e acadêmico, sem afiliação com a Zuoya, a BOYI ou a Anthropic. Os nomes dos produtos pertencem aos seus donos.",
  "foot.code": "Código-fonte, licença MIT",
  "started.title": "Seu download está começando",
  "started.1": "Abra o <b>BetterGMK87-setup.exe</b> nos seus downloads.",
  "started.2": "Se o Windows mostrar um aviso, clique em <b>Mais informações</b> e depois em <b>Executar assim mesmo</b>.",
  "started.3": "Aceite os termos, instale e ligue o teclado pelo cabo USB.",
  "started.close": "Entendi",
  "started.again": "Não aconteceu nada? Baixe de novo",
};

/* Texts made by this script. */
const TEXT = {
  en: {
    version: (v, mb) => `Version ${v}, ${mb} MB`,
    stays: "Stays on the keyboard, even with the app closed. Needs the project's firmware.",
    live: "Live, with the app open and the USB cable. Needs the project's firmware.",
    working: "Claude Code is working",
    waiting: "Claude Code is waiting for you",
    idle: "Claude Code is idle",
    hook: "The screen changes by itself, through a hook the app installs with one click.",
    clock: (n) => `Clock ${n}`,
    liveClock: (n) => `Live clock ${n}`,
    stored: { cat: "Cat GIF", logo: "Logo", waves: "Waves GIF", status: "Status", photo: "Photo" },
    info: (start, n) => `Starts at frame ${start} and has ${n} ${n > 1 ? "frames" : "frame"}. Nothing was sent.`,
  },
  pt: {
    version: (v, mb) => `Versão ${v}, ${mb.replace(".", ",")} MB`,
    stays: "Fica no teclado, mesmo com o app fechado. Precisa do firmware do projeto.",
    live: "Ao vivo, com o app aberto e o cabo USB. Precisa do firmware do projeto.",
    working: "Claude Code trabalhando",
    waiting: "Claude Code esperando você",
    idle: "Claude Code parado",
    hook: "A tela muda sozinha, por um hook que o app instala com um clique.",
    clock: (n) => `Relógio ${n}`,
    liveClock: (n) => `Relógio ao vivo ${n}`,
    stored: { cat: "GIF do gato", logo: "Logo", waves: "GIF de ondas", status: "Status", photo: "Foto" },
    info: (start, n) => `Começa no quadro ${start} e tem ${n} ${n > 1 ? "quadros" : "quadro"}. Nada foi enviado.`,
  },
};

const $ = (id) => document.getElementById(id);
const root = document.documentElement;
const EN = {};
let lang = "en";

function store(key, value) {
  try { localStorage.setItem(key, value); } catch (_) { /* private mode */ }
}

function stored(key) {
  try { return localStorage.getItem(key); } catch (_) { return null; }
}

/** The English text is the one in the page; it is kept the first time it is replaced. */
function translate(attribute, read, write) {
  document.querySelectorAll(`[${attribute}]`).forEach((el) => {
    const key = el.getAttribute(attribute);
    if (!(key in EN)) EN[key] = read(el);
    write(el, lang === "pt" ? PT[key] : EN[key]);
  });
}

function applyLanguage(next) {
  lang = next;
  root.lang = next === "pt" ? "pt-BR" : "en";
  translate("data-i18n", (el) => el.innerHTML, (el, text) => { el.innerHTML = text; });
  translate("data-i18n-label", (el) => el.getAttribute("aria-label"), (el, text) => el.setAttribute("aria-label", text));
  translate("data-i18n-alt", (el) => el.alt, (el, text) => { el.alt = text; });
  $("lang").textContent = next === "pt" ? "EN" : "PT";
  for (const theme of ["light", "dark"]) $(`shot-${theme}`).src = `img/app-lights-${theme}-${next}.webp`;
  showRelease();
  nameScreens();
  buildStrip();
}

/* ---------- Download ---------- */

let release = null;

function showRelease() {
  if (!release) return;
  document.querySelectorAll("[data-release]").forEach((el) => {
    el.textContent = TEXT[lang].version(release.version, release.size);
  });
}

// The button always points to the latest release; this only tells which one it is.
fetch("https://api.github.com/repos/caiobasf/BetterGMK87/releases/latest")
  .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
  .then((r) => {
    const setup = r.assets.find((a) => a.name === "BetterGMK87-setup.exe");
    if (!setup) return;
    release = { version: r.tag_name.replace(/^v/, ""), size: (setup.size / 1048576).toFixed(1) };
    showRelease();
  })
  .catch(() => { /* offline or over the limit: the button works without it */ });

const onWindows = /Windows/.test(navigator.userAgent);
document.querySelectorAll(".other-system").forEach((el) => { el.hidden = onWindows; });
document.querySelectorAll("[data-download]").forEach((el) => {
  el.addEventListener("click", () => { if (onWindows) $("started").showModal(); });
});

/* ---------- Stripes: same path as `theme::stripes` in the app ---------- */

const STRIPES = ["--green", "--yellow", "--orange", "--red", "--violet", "--blue"];

function drawStripes(svg) {
  const { width, height } = svg.getBoundingClientRect();
  const each = Math.min(27, Math.max(13, width / 52));
  const top = height * Number(svg.dataset.top);
  const band = each * STRIPES.length;
  const bend = width - Math.min(230, width * 0.16);
  const angle = 0.55;
  const inner = each * 3;
  const cy = top + band + inner;
  if (!svg.children.length) {
    for (const color of STRIPES) {
      const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
      path.setAttribute("pathLength", "1");
      path.style.stroke = `var(${color})`;
      path.style.animationDelay = `${svg.children.length * 60}ms`;
      svg.append(path);
    }
  }
  svg.setAttribute("viewBox", `0 0 ${width} ${height}`);
  [...svg.children].forEach((path, i) => {
    const d = (i + 0.5) * each;
    const r = band + inner - d;
    const x = bend + Math.sin(angle) * r;
    const y = cy - Math.cos(angle) * r;
    const far = width - bend + band * 2;
    path.style.strokeWidth = each + 0.8;
    path.setAttribute("d", `M-4 ${top + d}H${bend}A${r} ${r} 0 0 1 ${x} ${y}l${Math.cos(angle) * far} ${Math.sin(angle) * far}`);
  });
}

const resized = new ResizeObserver((entries) => entries.forEach((e) => drawStripes(e.target)));
document.querySelectorAll(".stripes").forEach((svg) => resized.observe(svg));

/* ---------- Keyboard lights ---------- */

// Places in the 2016x833 picture of the keyboard: x of the first key, y, widths in key units.
const UNIT = 100.6;
const ones = (n) => Array(n).fill(1);
const ROWS = [
  [95, 95, [1]], [220.5, 95, ones(4)], [648, 95, ones(4)], [1075.5, 95, ones(4)], [1503, 95, [1]],
  [95, 221, [...ones(13), 2]], [95, 321, [1.5, ...ones(12), 1.5]], [95, 422, [1.75, ...ones(11), 2.25]],
  [95, 522, [2.25, ...ones(10), 2.75]], [95, 623, [1.25, 1.25, 1.25, 6.25, 1.25, 1.25, 1.25, 1.25]],
  [1629, 221, ones(3)], [1629, 321, ones(3)], [1729.5, 522, [1]], [1629, 623, ones(3)],
];
const KEYS = ROWS.flatMap(([x, y, widths]) => widths.map((w) => {
  const key = { x, y, w: w * UNIT - 9 };
  x += w * UNIT;
  return key;
}));

const glow = $("glow").getContext("2d");
const legends = $("legends").getContext("2d");
const SCALE = glow.canvas.width / 2016;

function mask(draw) {
  const canvas = document.createElement("canvas");
  canvas.width = glow.canvas.width;
  canvas.height = glow.canvas.height;
  const c = canvas.getContext("2d");
  c.scale(SCALE, SCALE);
  c.fillStyle = "#fff";
  draw(c);
  return canvas;
}

const face = (c, k) => c.roundRect(k.x + 7, k.y + 5, k.w - 14, 75, 13);

// The rim of each key and the light around it; the top stays clear, so the letters can be read.
const rims = mask((c) => {
  c.shadowColor = "#fff";
  c.shadowBlur = 22 * SCALE;
  for (const k of KEYS) { c.beginPath(); c.roundRect(k.x, k.y, k.w, 91, 18); c.fill(); }
  c.shadowBlur = 0;
  c.globalCompositeOperation = "destination-out";
  for (const k of KEYS) { c.beginPath(); face(c, k); c.fill(); }
});
const faces = mask((c) => {
  for (const k of KEYS) { c.beginPath(); face(c, k); c.fill(); }
});

const reduced = matchMedia("(prefers-reduced-motion: reduce)");
let effect = "wave";

/** Paints the canvas with the colors of the moment; the masks then cut the keys out. */
function paintLight(c, t, lightness) {
  const { width: w, height: h } = c.canvas;
  if (effect === "wave" || effect === "equalizer") {
    const g = c.createLinearGradient(0, 0, w, 0);
    const shift = effect === "wave" ? t * 70 : 0;
    for (let i = 0; i <= 18; i++) g.addColorStop(i / 18, `hsl(${(((i * 20 - shift) % 360) + 360) % 360} 100% ${lightness}%)`);
    c.fillStyle = g;
  } else {
    c.fillStyle = `hsl(193 100% ${lightness}%)`;
  }
  if (effect !== "equalizer") {
    c.fillRect(0, 0, w, h);
    return;
  }
  for (const k of KEYS) {
    const x = (k.x + k.w / 2) / UNIT;
    const level = 0.5 + 0.28 * Math.sin(t * 5.1 + x * 1.7) + 0.22 * Math.sin(t * 8.3 - x * 0.9);
    if ((714 - k.y) / UNIT > 1 + level * 5.5) continue;
    c.fillRect((k.x - 5) * SCALE, (k.y - 5) * SCALE, (k.w + 10) * SCALE, 101 * SCALE);
  }
}

function paintKeys(t) {
  const lit = effect === "off" ? 0 : effect === "breathing" ? 0.55 + 0.45 * Math.sin(t * 2) : 1;
  // The letters need contrast with the key they are on.
  const onDark = root.dataset.theme === "dark";
  for (const [c, cut] of [[glow, rims], [legends, faces]]) {
    c.globalCompositeOperation = "source-over";
    c.clearRect(0, 0, c.canvas.width, c.canvas.height);
    c.canvas.style.opacity = lit * (cut === rims ? 0.92 : 0.8);
    if (!lit) continue;
    paintLight(c, t, cut === rims ? 50 : onDark ? 64 : 34);
    c.globalCompositeOperation = "destination-in";
    c.drawImage(cut, 0, 0);
  }
}

let boardSeen = true;
new IntersectionObserver(([e]) => { boardSeen = e.isIntersecting; }).observe($("board"));

let last = 0;
function frame(ms) {
  if (boardSeen && !reduced.matches && ms - last > 32) {
    last = ms;
    paintKeys(ms / 1000);
  }
  requestAnimationFrame(frame);
}

$("effects").addEventListener("click", (e) => {
  const button = e.target.closest("button");
  if (!button) return;
  effect = button.dataset.fx;
  press($("effects"), button);
  paintKeys(reduced.matches ? 0.8 : performance.now() / 1000);
});

function press(group, button) {
  group.querySelectorAll("button").forEach((b) => b.setAttribute("aria-pressed", String(b === button)));
}

/* ---------- Keyboard screen ---------- */

// The 13 clocks are in img/clocks.webp, four per line: `BetterGMK87 export-clocks` draws them.
const clock = (i, name, note) => ({
  background: `url("img/clocks.webp") ${(i % 4) / 3 * 100}% ${Math.floor(i / 4) / 3 * 100}% / 400% 400%`,
  name, note,
});
const gif = (file, name) => ({ background: `url("img/${file}") center / 100% 100%`, name: () => TEXT[lang][name], note: "hook" });
const SCREENS = [
  ...Array.from({ length: 8 }, (_, i) => clock(i, () => TEXT[lang].clock(i + 1), "stays")),
  ...Array.from({ length: 5 }, (_, i) => clock(i + 8, () => TEXT[lang].liveClock(i + 1), "live")),
  gif("clawd-coding.gif", "working"),
  gif("clawd-wizard.gif", "working"),
  gif("clawd-detective.gif", "working"),
  gif("clawd-question.gif", "waiting"),
  gif("clawd-sleeping.gif", "idle"),
];
let shown = 0;

function showScreen(i) {
  shown = i;
  document.querySelectorAll("[data-tft]").forEach((el) => { el.style.background = SCREENS[i].background; });
  press($("choices"), $("choices").children[i]);
  $("screen-name").textContent = SCREENS[i].name();
  $("screen-note").textContent = TEXT[lang][SCREENS[i].note];
}

SCREENS.forEach((screen, i) => {
  const button = document.createElement("button");
  button.type = "button";
  button.style.background = screen.background;
  button.addEventListener("click", () => showScreen(i));
  $("choices").append(button);
});

function nameScreens() {
  SCREENS.forEach((screen, i) => $("choices").children[i].setAttribute("aria-label", screen.name()));
  showScreen(shown);
}

/* ---------- Memory strip ---------- */

const STORED = [
  ["cat", 18, "--orange"], ["logo", 1, "--red"], ["waves", 24, "--blue"], ["status", 1, "--green"], ["photo", 1, "--violet"],
];
let picked = "waves";

function buildStrip() {
  const strip = $("strip");
  const legend = $("legend");
  strip.replaceChildren();
  legend.replaceChildren();
  const pick = (id) => {
    picked = id;
    const cells = [...strip.children];
    cells.forEach((c) => c.classList.toggle("on", c.dataset.id === id));
    [...legend.children].forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.id === id)));
    const start = cells.findIndex((c) => c.dataset.id === id);
    $("strip-info").textContent = TEXT[lang].info(start, STORED.find(([s]) => s === id)[1]);
  };
  for (const [id, count, color] of STORED) {
    for (let i = 0; i < count; i++) {
      const cell = document.createElement("i");
      cell.style.setProperty("--c", `var(${color})`);
      cell.dataset.id = id;
      cell.addEventListener("click", () => pick(id));
      strip.append(cell);
    }
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.id = id;
    button.style.setProperty("--c", `var(${color})`);
    button.textContent = TEXT[lang].stored[id];
    button.addEventListener("click", () => pick(id));
    legend.append(button);
  }
  while (strip.children.length < 90) {
    const cell = document.createElement("i");
    cell.className = "free";
    strip.append(cell);
  }
  pick(picked);
}

/* ---------- Start ---------- */

$("theme").addEventListener("click", () => {
  root.dataset.theme = root.dataset.theme === "dark" ? "light" : "dark";
  store("theme", root.dataset.theme);
  paintKeys(reduced.matches ? 0.8 : performance.now() / 1000);
});
$("lang").addEventListener("click", () => {
  applyLanguage(lang === "pt" ? "en" : "pt");
  store("lang", lang);
});

applyLanguage(stored("lang") || ((navigator.language || "").toLowerCase().startsWith("pt") ? "pt" : "en"));
paintKeys(0.8);
requestAnimationFrame(frame);

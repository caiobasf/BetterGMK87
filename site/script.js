"use strict";

/* ---------- Language ---------- */

const PT = {
  "nav.demo": "Demonstração",
  "nav.features": "Recursos",
  "nav.how": "Como funciona",
  "nav.start": "Começar",
  "hero.eyebrow": "Código aberto · Windows · Rust",
  "hero.title": "Seu GMK87, finalmente liberado.",
  "hero.lead": "O BetterGMK87 substitui o software original do Zuoya GMK87 por um único <code>.exe</code> rápido: luzes RGB, troca de teclas, macros e uma tela que faz muito mais do que mostrar dois GIFs.",
  "hero.cta1": "Começar",
  "hero.cta2": "Ver funcionando",
  "hero.f1": "quadros, divididos em quantas telas você quiser",
  "hero.f2": "para trocar de tela, sem reenviar nada",
  "hero.f3": "instalador, ou um .exe portátil",
  "fx.wave": "Onda",
  "fx.breathe": "Respiração",
  "fx.rainbow": "Arco-íris",
  "fx.static": "Fixa",
  "fx.off": "Apagado",
  "demo.title": "A tela acompanha o que você está fazendo",
  "demo.sub": "Ligue ao Claude Code e o teclado mostra quando ele está trabalhando, quando precisa da sua permissão e quando terminou. Ou troque de tela você mesmo, por atalho, pela bandeja ou pelo app.",
  "state.working": "Trabalhando",
  "state.waiting": "Esperando você",
  "state.idle": "Parado",
  "state.status": "Uso",
  "state.clock": "Relógio",
  "demo.auto": "Tocar sozinho",
  "feat.title": "Tudo o que o teclado sabe fazer, num lugar só",
  "feat.screens.t": "Telas sem limite",
  "feat.screens.d": "Arraste GIFs, PNGs, JPGs ou BMPs. Corte, aproxime, gire, recorte GIFs e encaixe tudo nos 90 quadros do teclado. Cinco GIFs, uma foto e um status? Pode.",
  "feat.switch.t": "Troca na hora",
  "feat.switch.d": "O teclado só conhece dois slots. O BetterGMK87 move os dois pelos quadros gravados, então qualquer tela aparece em cerca de 0,1 s, sem enviar nada.",
  "feat.light.t": "Iluminação",
  "feat.light.d": "Empilhe efeitos em camadas, cada uma com olho, opacidade e velocidade; a de cima prevalece. Os 18 efeitos com prévia animada, uma onda com degradê nas cores que você quiser e um efeito de som que segue o áudio do computador, de barras contínuas a um equalizador por frequência. Roda de cor com barra de claridade e RGB, cores prontas e guardadas, cor única e por tecla, e o LED lateral.",
  "feat.keys.t": "Teclas e macros",
  "feat.keys.d": "Troque a função de qualquer tecla e do botão giratório, com e sem Fn, num teclado desenhado como o de verdade. Guarde até 16 macros de texto e salve perfis, cada um com seu ícone.",
  "feat.claude.t": "Integração com o Claude Code",
  "feat.claude.d": "Um clique instala os hooks. Uma tela de status mostra o contexto usado e os limites de 5 horas e 7 dias em barras, no próprio teclado. Um hook do Spotify mostra a música tocando, com a capa e a linha de reprodução. Um hook funciona por vez.",
  "feat.clock.t": "Relógios",
  "feat.clock.d": "Oito visuais para o relógio do próprio teclado e cinco ao vivo, com segundos, processador e memória. Escolha o que mostrar e sincronize a hora com o PC.",
  "feat.hotkeys.t": "Atalhos e bandeja",
  "feat.hotkeys.d": "Atalhos globais para a próxima tela, a anterior ou uma específica. O app fica quietinho na bandeja e, uma vez por dia, avisa se saiu uma versão nova (é opcional e dá para desligar).",
  "feat.extras.t": "Extras",
  "feat.extras.d": "Um teste de teclas que acende cada tecla apertada, um typing test com WPM e recordes, o GMblocK (minigame de blocos caindo, jogado no teclado e mostrado na tela dele), temas claro e escuro, português, inglês e chinês.",
  "feat.wireless.t": "Sem fio, com o firmware do projeto",
  "feat.wireless.d": "Um firmware modificado opcional traz troca de tela e envio pelo receptor 2.4 GHz, nível da bateria, ajustes salvos no teclado e atualização segura, com volta.",
  "how.title": "Como funciona",
  "how.flow.t": "Uma thread só fala com o teclado",
  "how.flow.1": "Você (janela, atalhos, bandeja) e o Claude Code (hooks, por um named pipe) mandam pedidos ao app.",
  "how.flow.2": "Uma única thread transforma os pedidos em pacotes USB HID, um de cada vez.",
  "how.flow.3": "Toda gravação de configuração é ler → modificar → gravar: bytes desconhecidos ficam como estavam.",
  "how.flow.4": "Com o firmware original, só são enviadas sequências capturadas do app oficial, e os testes comparam byte a byte com capturas reais.",
  "how.mem.t": "Trocar de tela sem reenviar",
  "how.mem.d": "Cada imagem ou quadro de GIF vira um quadro 240×135 em RGB565. Todas as telas ficam em sequência nos 90 quadros de memória do teclado. Para mostrar uma, o app só muda onde o slot começa e quantos quadros ele tem. Clique numa tela:",
  "start.title": "Começar",
  "start.req.t": "Requisitos",
  "start.req.1": "Windows 10 ou 11, 64 bits.",
  "start.req.2": "Um Zuoya GMK87 no cabo USB (firmware original até a V0105). Com o firmware do projeto, também pelo receptor 2.4 GHz.",
  "start.req.3": "Feche o app oficial antes: os dois falariam com a mesma interface.",
  "start.build.t": "Compilar do código",
  "start.build.c1": "# Rust estável + Visual Studio Build Tools (C++ e Windows SDK)",
  "start.build.c2": "# experimente sem teclado",
  "start.build.note": 'Prefere pronto? O instalador e o .exe portátil estão na <a href="https://github.com/caiobasf/BetterGMK87/releases/latest">página de versões</a>. Nada é coletado automaticamente: os relatórios de falha são opcionais, e você vê cada um antes de enviar.',
  "start.warn": "Enviar imagens apaga as imagens gravadas no teclado, e o teclado não deixa ler de volta: guarde seus arquivos. O firmware do projeto é opcional e experimental; gravar firmware pode inutilizar um teclado.",
  "foot.1": "O BetterGMK87 é um projeto independente, sem afiliação com a Zuoya ou a Anthropic. Claude Code é marca da Anthropic.",
};

/* Texts drawn inside the demo (screen, terminal, memory strip). */
const TEXT = {
  en: {
    working: "WORKING", waiting: "NEEDS YOU", idle: "ALL DONE", allow: "Allow?",
    context: "CONTEXT", resets: "resets",
    screens: { cat: "Cat GIF", logo: "Logo", waves: "Waves GIF", status: "Status", photo: "Photo" },
    free: "free",
    info: (s, start, n) => `${s}: slot 1 starts at frame ${start}, ${n} frame${n > 1 ? "s" : ""}. Switch: ~0.1 s, nothing uploaded.`,
    term: {
      prompt: "refactor the upload worker",
      read: "Reading crates/gmk87-app/src/worker.rs",
      edit: "Editing worker.rs (+42 −18)",
      ask: "Allow Bash(cargo test)?  1. Yes  2. No",
      yes: "1",
      run: "Running cargo test",
      pass: "214 passed, 0 failed",
      done: "Done. The upload worker now resends only changed frames.",
      hotkey: "# Ctrl+Alt+K: next screen",
      manual: "# you picked a screen in the app",
    },
  },
  pt: {
    working: "TRABALHANDO", waiting: "TE ESPERANDO", idle: "PRONTO", allow: "Permitir?",
    context: "CONTEXTO", resets: "zera",
    screens: { cat: "GIF do gato", logo: "Logo", waves: "GIF de ondas", status: "Status", photo: "Foto" },
    free: "livre",
    info: (s, start, n) => `${s}: slot 1 começa no quadro ${start}, ${n} quadro${n > 1 ? "s" : ""}. Troca: ~0,1 s, nada enviado.`,
    term: {
      prompt: "refatore o worker de envio",
      read: "Lendo crates/gmk87-app/src/worker.rs",
      edit: "Editando worker.rs (+42 −18)",
      ask: "Permitir Bash(cargo test)?  1. Sim  2. Não",
      yes: "1",
      run: "Rodando cargo test",
      pass: "214 passaram, 0 falharam",
      done: "Pronto. O worker agora reenvia só os quadros que mudaram.",
      hotkey: "# Ctrl+Alt+K: próxima tela",
      manual: "# você escolheu uma tela no app",
    },
  },
};

const EN = {};
let lang = "en";
const L = () => TEXT[lang];

function applyLanguage(next) {
  lang = next;
  document.documentElement.lang = next === "pt" ? "pt-BR" : "en";
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    const key = el.dataset.i18n;
    if (!(key in EN)) EN[key] = el.innerHTML;
    el.innerHTML = next === "pt" && PT[key] ? PT[key] : EN[key];
  });
  document.getElementById("lang").textContent = next === "pt" ? "EN" : "PT";
  try { localStorage.setItem("lang", next); } catch (_) { /* private mode */ }
  buildStrip();
  restartScript();
}

/* ---------- Drawn keyboard and lighting ---------- */

// [label, width in units, gap before in units]
const ROWS = [
  [["Esc", 1], ["F1", 1, .25], ["F2", 1], ["F3", 1], ["F4", 1], ["F5", 1, .25], ["F6", 1], ["F7", 1], ["F8", 1],
    ["F9", 1, .25], ["F10", 1], ["F11", 1], ["F12", 1], ["PrtSc", 1, .25]],
  [["`", 1], ["1", 1], ["2", 1], ["3", 1], ["4", 1], ["5", 1], ["6", 1], ["7", 1], ["8", 1], ["9", 1], ["0", 1],
    ["-", 1], ["=", 1], ["Backspace", 2], ["Ins", 1, .25], ["Home", 1], ["PgUp", 1]],
  [["Tab", 1.5], ["Q", 1], ["W", 1], ["E", 1], ["R", 1], ["T", 1], ["Y", 1], ["U", 1], ["I", 1], ["O", 1], ["P", 1],
    ["[", 1], ["]", 1], ["\\", 1.5], ["Del", 1, .25], ["End", 1], ["PgDn", 1]],
  [["Caps", 1.75], ["A", 1], ["S", 1], ["D", 1], ["F", 1], ["G", 1], ["H", 1], ["J", 1], ["K", 1], ["L", 1], [";", 1],
    ["'", 1], ["Enter", 2.25]],
  [["Shift", 2.25], ["Z", 1], ["X", 1], ["C", 1], ["V", 1], ["B", 1], ["N", 1], ["M", 1], [",", 1], [".", 1], ["/", 1],
    ["Shift", 2.75], ["↑", 1, 1.25]],
  [["Ctrl", 1.25], ["Win", 1.25], ["Alt", 1.25], ["", 6.25], ["AltGr", 1.25], ["Fn", 1.25], ["Menu", 1.25], ["Ctrl", 1.25],
    ["←", 1, .25], ["↓", 1], ["→", 1]],
];
const LIGHT_KEYS = new Set(["Esc", "Enter"]);
const keys = [];
let effect = "wave";

function buildKeyboard() {
  const host = document.getElementById("keys");
  ROWS.forEach((row, r) => {
    let x = 0.3;
    const y = r === 0 ? 0.3 : 0.55 + r;
    row.forEach(([label, w, gap = 0]) => {
      x += gap;
      const el = document.createElement("div");
      el.className = "key" + (LIGHT_KEYS.has(label) ? " light" : "");
      el.textContent = label;
      el.style.left = `calc(var(--u) * ${x} + 1.5px)`;
      el.style.top = `calc(var(--u) * ${y} + 1.5px)`;
      el.style.width = `calc(var(--u) * ${w} - 3px)`;
      el.style.height = `calc(var(--u) - 3px)`;
      host.appendChild(el);
      keys.push({ el, cx: x + w / 2, cy: y + 0.5, light: LIGHT_KEYS.has(label) });
      x += w;
    });
  });
  document.querySelectorAll("#effects button").forEach((b) => {
    b.addEventListener("click", () => {
      effect = b.dataset.fx;
      document.querySelectorAll("#effects button").forEach((o) => o.classList.toggle("on", o === b));
    });
  });
}

function paintKeys(t) {
  for (const k of keys) {
    let hue = 168, sat = 70, on = 1;
    switch (effect) {
      case "wave": hue = (k.cx * 22 + k.cy * 8 - t * 90) % 360; break;
      case "breathe": on = 0.15 + 0.85 * (0.5 + 0.5 * Math.sin(t * 2.2)); break;
      case "rainbow": hue = (t * 60) % 360; break;
      case "static": break;
      case "off": on = 0; break;
    }
    if (hue < 0) hue += 360;
    if (on === 0) {
      k.el.style.background = "";
      k.el.style.setProperty("--glow", "transparent");
      k.el.style.color = "";
      continue;
    }
    const glow = `hsl(${hue} 95% 58% / ${0.75 * on})`;
    k.el.style.setProperty("--glow", glow);
    if (!k.light) {
      k.el.style.background = `hsl(${hue} ${sat}% ${12 + 16 * on}%)`;
      k.el.style.color = `hsl(${hue} 90% ${70 + 15 * on}%)`;
    }
  }
}

/* ---------- The 240×135 screen ---------- */

const W = 240, H = 135;
const big = document.getElementById("tft-big").getContext("2d");
const small = document.getElementById("tft-small").getContext("2d");
let screen = "working";

function text(ctx, s, x, y, size, color, align = "left") {
  ctx.font = `bold ${size}px Consolas, "Cascadia Mono", monospace`;
  ctx.fillStyle = color;
  ctx.textAlign = align;
  ctx.textBaseline = "alphabetic";
  ctx.fillText(s, x, y);
}

function rect(ctx, x, y, w, h, c) {
  ctx.fillStyle = c;
  ctx.fillRect(Math.round(x), Math.round(y), Math.round(w), Math.round(h));
}

// Pseudo-random but stable sparks for each strike.
function sparks(ctx, x, y, age, seed) {
  for (let i = 0; i < 9; i++) {
    const a = Math.PI * (1.05 + 0.9 * ((seed * 13 + i * 7) % 10) / 10);
    const v = 38 + ((seed + i * 11) % 7) * 6;
    const px = x + Math.cos(a) * v * age;
    const py = y + Math.sin(a) * v * age + 70 * age * age;
    rect(ctx, px, py, 3, 3, i % 3 ? "#ffd166" : "#fff3b0");
  }
}

function drawWorking(ctx, t) {
  rect(ctx, 0, 0, W, H, "#0d1117");
  // anvil
  rect(ctx, 92, 100, 72, 9, "#8a949e");
  rect(ctx, 80, 100, 14, 5, "#8a949e");
  rect(ctx, 108, 109, 40, 8, "#5f6973");
  rect(ctx, 98, 117, 60, 8, "#4b545c");
  // hammer: raise slowly, strike fast
  const period = 0.9;
  const p = (t % period) / period;
  const lift = p < 0.75 ? Math.sin((p / 0.75) * Math.PI / 2) : 1 - (p - 0.75) / 0.25;
  const angle = -0.15 - lift * 1.0;
  ctx.save();
  ctx.translate(176, 96);
  ctx.rotate(angle);
  rect(ctx, -62, -4, 58, 7, "#9a5b2c");
  rect(ctx, -76, -16, 18, 30, "#f0a23c");
  rect(ctx, -76, -16, 18, 5, "#ffc46b");
  ctx.restore();
  const strike = Math.floor(t / period);
  const age = (t % period) / period;
  if (age < 0.35) sparks(ctx, 120, 98, age * 2.2, strike);
  const dots = ".".repeat(1 + (Math.floor(t * 2.5) % 3));
  text(ctx, L().working + dots, 12, 26, 15, "#6fd6c4");
}

function drawWaiting(ctx, t) {
  const pulse = 0.5 + 0.5 * Math.sin(t * 5);
  rect(ctx, 0, 0, W, H, "#16110a");
  ctx.strokeStyle = `rgba(255, 209, 102, ${0.25 + 0.5 * pulse})`;
  ctx.lineWidth = 4;
  ctx.beginPath();
  ctx.arc(W / 2, 62, 30 + pulse * 6, 0, Math.PI * 2);
  ctx.stroke();
  rect(ctx, W / 2 - 4, 42, 8, 26, "#ffd166");
  rect(ctx, W / 2 - 4, 74, 8, 8, "#ffd166");
  text(ctx, L().waiting, W / 2, 122, 15, "#ffd166", "center");
}

function drawIdle(ctx, t) {
  rect(ctx, 0, 0, W, H, "#0b1410");
  const s = 1 + 0.04 * Math.sin(t * 2);
  ctx.save();
  ctx.translate(W / 2, 58);
  ctx.scale(s, s);
  ctx.strokeStyle = "#7bd88f";
  ctx.lineWidth = 9;
  ctx.lineCap = "square";
  ctx.beginPath();
  ctx.moveTo(-26, 0);
  ctx.lineTo(-8, 18);
  ctx.lineTo(28, -20);
  ctx.stroke();
  ctx.restore();
  text(ctx, L().idle, W / 2, 118, 15, "#7bd88f", "center");
  for (let i = 0; i < 3; i++) {
    const on = Math.floor(t * 1.5) % 3 === i;
    rect(ctx, W / 2 - 14 + i * 12, 126, 5, 5, on ? "#7bd88f" : "#2c4a35");
  }
}

function barColor(v) {
  return v < 70 ? "#7bd88f" : v < 90 ? "#ffd166" : "#ef6461";
}

function drawStatus(ctx, t) {
  rect(ctx, 0, 0, W, H, "#0d1117");
  const now = new Date();
  const later = new Date(now.getTime() + 3.2 * 3600e3);
  const hhmm = `${String(later.getHours()).padStart(2, "0")}:${String(later.getMinutes()).padStart(2, "0")}`;
  const rows = [
    [L().context, 42 + Math.round(3 * Math.sin(t / 2)), ""],
    ["5H", 13, `${L().resets} ${hhmm}`],
    ["7D", 74, `${L().resets} ${lang === "pt" ? "sex" : "Fri"}`],
  ];
  rows.forEach(([label, v, sub], i) => {
    const y = 16 + i * 40;
    text(ctx, label, 12, y + 10, 12, "#cfd6dc");
    text(ctx, `${v}%`, W - 12, y + 10, 12, barColor(v), "right");
    rect(ctx, 12, y + 15, W - 24, 10, "#252c33");
    rect(ctx, 12, y + 15, (W - 24) * v / 100, 10, barColor(v));
    if (sub) text(ctx, sub, 12, y + 36, 10, "#7d8891");
  });
}

function drawClock(ctx, t) {
  rect(ctx, 0, 0, W, H, "#06121c");
  const d = new Date();
  const colon = Math.floor(t * 2) % 2 ? " " : ":";
  const s = `${String(d.getHours()).padStart(2, "0")}${colon}${String(d.getMinutes()).padStart(2, "0")}`;
  text(ctx, s, W / 2, 82, 52, "#e6f4ff", "center");
  const date = d.toLocaleDateString(lang === "pt" ? "pt-BR" : "en-US", { weekday: "short", day: "numeric", month: "short" });
  text(ctx, date.toUpperCase(), W / 2, 112, 13, "#5fa8d3", "center");
}

const SCENES = { working: drawWorking, waiting: drawWaiting, idle: drawIdle, status: drawStatus, clock: drawClock };

function drawScreen(t) {
  big.imageSmoothingEnabled = false;
  SCENES[screen](big, t);
  small.imageSmoothingEnabled = false;
  small.drawImage(big.canvas, 0, 0);
}

function setScreen(name) {
  screen = name;
  document.querySelectorAll("#states button").forEach((b) => b.classList.toggle("on", b.dataset.state === name));
}

/* ---------- Terminal script ---------- */

const term = document.getElementById("term");
const autoBox = document.getElementById("auto");
let timers = [];

function line(html) {
  term.insertAdjacentHTML("beforeend", html + "\n");
  const all = term.innerHTML.split("\n");
  if (all.length > 15) term.innerHTML = all.slice(-15).join("\n");
}

function esc(s) {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;");
}

function hook(state) {
  line(`<span class="dim">  hook → BetterGMK87 event ${state}</span>`);
}

function steps() {
  const m = L().term;
  return [
    [0, () => { term.innerHTML = ""; line(`<span class="p">&gt;</span> ${esc(m.prompt)}`); setScreen("working"); hook("working"); }],
    [900, () => line(`<span class="ok">●</span> ${esc(m.read)}`)],
    [1900, () => line(`<span class="ok">●</span> ${esc(m.edit)}`)],
    [3300, () => { line(`<span class="ask">? ${esc(m.ask)}</span>`); setScreen("waiting"); hook("waiting"); }],
    [6200, () => { line(`<span class="p">&gt;</span> ${m.yes}`); setScreen("working"); hook("working"); }],
    [7000, () => line(`<span class="ok">●</span> ${esc(m.run)}`)],
    [8600, () => line(`  <span class="ok">✓</span> ${esc(m.pass)}`)],
    [9400, () => { line(`<span class="ok">✓</span> ${esc(m.done)}`); setScreen("idle"); hook("idle"); }],
    [12400, () => { line(`<span class="dim">${esc(m.hotkey)}</span>`); setScreen("status"); }],
    [15000, () => { line(`<span class="dim">${esc(m.hotkey)}</span>`); setScreen("clock"); }],
    [18000, () => restartScript()],
  ];
}

function stopScript() {
  timers.forEach(clearTimeout);
  timers = [];
}

function restartScript() {
  stopScript();
  if (!autoBox.checked) return;
  for (const [at, fn] of steps()) timers.push(setTimeout(fn, at));
}

function setupDemo() {
  document.querySelectorAll("#states button").forEach((b) => {
    b.addEventListener("click", () => {
      autoBox.checked = false;
      stopScript();
      const s = b.dataset.state;
      setScreen(s);
      if (s === "working" || s === "waiting" || s === "idle") hook(s);
      else line(`<span class="dim">${esc(L().term.manual)}</span>`);
    });
  });
  autoBox.addEventListener("change", restartScript);
}

/* ---------- Memory strip ---------- */

const STORED = [
  ["cat", 18, "#f0a23c"],
  ["logo", 1, "#6fd6c4"],
  ["waves", 24, "#5fa8d3"],
  ["status", 1, "#7bd88f"],
  ["photo", 1, "#c792ea"],
];
let picked = "logo";

function buildStrip() {
  const strip = document.getElementById("strip");
  const legend = document.getElementById("strip-legend");
  strip.innerHTML = "";
  legend.innerHTML = "";
  let frame = 0;
  const ranges = {};
  for (const [id, n, color] of STORED) {
    ranges[id] = [frame, n];
    for (let i = 0; i < n; i++) {
      const c = document.createElement("i");
      c.style.setProperty("--c", color);
      c.dataset.id = id;
      c.title = `${L().screens[id]} · ${frame + i}`;
      c.addEventListener("click", () => pick(id));
      strip.appendChild(c);
    }
    frame += n;
    const b = document.createElement("button");
    b.dataset.id = id;
    b.style.setProperty("--c", color);
    b.innerHTML = `<b></b>${L().screens[id]} <small style="color:var(--muted)">${n}</small>`;
    b.addEventListener("click", () => pick(id));
    legend.appendChild(b);
  }
  for (; frame < 90; frame++) {
    const c = document.createElement("i");
    c.className = "free";
    c.title = `${L().free} · ${frame}`;
    strip.appendChild(c);
  }
  function pick(id) {
    picked = id;
    strip.querySelectorAll("i").forEach((c) => c.classList.toggle("on", c.dataset.id === id));
    legend.querySelectorAll("button").forEach((b) => b.classList.toggle("on", b.dataset.id === id));
    const [start, n] = ranges[id];
    document.getElementById("strip-info").textContent = L().info(L().screens[id], start, n);
  }
  pick(picked);
}

/* ---------- Start ---------- */

buildKeyboard();
setupDemo();
document.getElementById("lang").addEventListener("click", () => applyLanguage(lang === "pt" ? "en" : "pt"));
let saved = null;
try { saved = localStorage.getItem("lang"); } catch (_) { /* private mode */ }
applyLanguage(saved || ((navigator.language || "").toLowerCase().startsWith("pt") ? "pt" : "en"));
setScreen("working");

const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
let last = 0;
function frame(ms) {
  if (ms - last > 33) {
    last = ms;
    const t = ms / 1000;
    paintKeys(reduced ? 0 : t);
    drawScreen(reduced ? 0 : t);
  }
  requestAnimationFrame(frame);
}
requestAnimationFrame(frame);

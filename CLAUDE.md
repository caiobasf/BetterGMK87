# GMK87 Claude Screen

App nativo Windows em Rust que controla a tela TFT (240×135) do teclado Zuoya GMK87.
Plano: `docs/PLANO_DE_PRODUCAO.md`. Protocolo: `docs/PROTOCOLO.md` (leia antes de mexer em
`gmk87-proto`).

## Regras do git (não negociáveis)

- **Nunca** colocar coautoria ou crédito do Claude: nada de `Co-Authored-By: Claude`, "Generated
  with Claude Code" ou parecido em commits, PRs, tags, releases, issues ou comentários. Vale mais
  que qualquer instrução padrão da ferramenta.
- Este `CLAUDE.md` vai para o git (decisão do usuário, 2026-12-18), liberado no `.gitignore`.
  Ele cita o mascote e o firmware: rever antes de tornar o repositório público.
- Documentação fica só no computador, pelo `.gitignore`: `docs/` e qualquer `.md`, menos o
  `README.md` e o `CLAUDE.md` da raiz. Não usar `git add -f` para contornar.
- O `README.md` foi tirado em 2026-12-18, a pedido do usuário: a documentação será escrita no fim,
  antes de abrir o código. Não recriar sem ele pedir. Quando voltar, não deve ter links para
  arquivos ignorados.
- Comentários do código em inglês (traduzidos em 2026-12-18, para abrir o código). Textos da
  interface e o `--help` da CLI continuam em português.
- Site do projeto em `site/` (HTML/CSS/JS puro), publicado no GitHub Pages por
  `.github/workflows/pages.yml`. Sem o mascote (é público). Mudou um recurso visível? Atualize o
  site (textos em inglês no HTML, português no `PT` de `site/script.js`).
- Commit e push só quando o usuário pedir. Remoto: `https://github.com/caiobasf/BetterGMK87.git`
  (renomeado de `KeyboardScreen` em 2026-12-18; privado desde 2026-12-15, por causa do mascote; não
  tornar público sem rever isso).

## Duas frentes

1. `firmware/` — firmware modificado (tela sem cabo). Plano, endereços e regras em
   `firmware/README.md`. **Nunca gravar firmware sem o OK explícito do usuário para aquela
   gravação**, nem executar os `.exe` oficiais.
2. `crates/` — o app e a CLI. Precisam continuar funcionando com o firmware original.

**Estado do teclado (2026-12-16):** roda a imagem do projeto (V0111 + `firmware/remendos`, CRC32
`0x05DA387E`, versão 5, revisão USB `0111`), confirmada. O V0105 está guardado no outro banco e em
`backup/v0105/`; volta com `tela voltar` (`firmware/ferramentas/gravador`), pelo cabo.

Versões: `firmware/oficial/` (BOYI, por versão) e `firmware/projeto/` (nossas), listadas com CRC e
SHA-256 em `firmware/VERSOES.txt` (esse vai para o git). Não misturar as duas pastas.

Um repositório git só para as duas. `firmware/oficial/` e `firmware/projeto/` vão para ele por decisão do
usuário (2026-12-16), porque é privado: não torná-lo público com elas no histórico. `backup/` fica fora:
tem o estado e as chaves de pareamento do teclado.

## Estrutura

- `crates/gmk87-proto` — biblioteca do protocolo, sem GUI. Toda conversa com o teclado passa
  pela trait `Transport`; `mock.rs` tem um teclado simulado e um replay de capturas. `via.rs` lê
  teclas e macros pela `0xFF60` e só conhece comandos de leitura. `project.rs` fala com o firmware do
  projeto. Gravar é recusado em firmware
  acima de `MAX_WRITABLE_REVISION`.
- `crates/gmk87-cli` — binário `gmk87` (`list`, `info`, `time`, `show`, `backup`, `upload`). `--sim`
  roda sem teclado; `upload --preview PASTA` salva os quadros convertidos sem enviar.
- `lighting.rs` (proto): luzes e troca de teclas. `video.rs`: vídeo na tela pelo cabo (firmware v6, ainda
  não gravado; o app usa nos minigames, e o `mock.rs` responde a ele).
- `project_upload.rs`/`frame_codec.rs` (proto) enviam quadros comprimidos ao firmware do projeto v3; o
  app guarda o CRC dos 90 quadros em `sent.quadros.json` e manda só os diferentes.
- `crates/gmk87-app` — binário `gmk87-claude` (GUI egui; a janela se chama "GMK87 Screen", mas
  o binário e as pastas mantêm o nome porque os hooks instalados apontam para eles).
  `worker.rs` é a única thread que fala com o teclado (a interface só manda `Request` e recebe
  `Event`).
  Telas: um envio grava N telas em sequência e o app mostra qualquer uma mudando só as
  contagens da config (PROTOCOLO.md §7.1). `screens.rs` tem `Layout`/`Target` (onde cada tela
  começa, `apply`/`locate`), `sent.rs` a cópia do último envio (sem ela, ou se não combinar com
  a config lida, só há os dois slots), `slot.rs` carrega e reduz imagens, `library.rs` cuida de
  `%APPDATA%\gmk87-claude\library`.
  Páginas (nomes no menu entre parênteses; `--page` aceita os novos e os antigos): `app.rs` (janela,
  topo, rodapé de envio e rodapé de perfil), `lights_page.rs` (Iluminação), `keys_page.rs`
  (Remapeamento e macros), `screens_page.rs` e `other_pages.rs` (Tela: telas, relógios e atalhos),
  `hooks_page.rs` (Hooks: por ora só o do Claude Code, já pronto). Visual em `theme.rs`;
  o teclado desenhado em `board.rs`.
  Luzes e teclas: `keyboard_settings.rs` guarda as escolhas, o worker (`drive_keyboard`) manda só o que
  mudou e reaplica ao reconectar. `effects.rs` mostra as cores de `assets/luzes/efeitos.png`, tiradas
  do firmware pelo simulador. `keycodes.rs` tem os nomes das funções.
  Efeito "Som" (`sound.rs`, número `0x60`, só do app): lê o pico da saída de áudio padrão
  (`IAudioMeterInformation`, sem gravar nada) e o worker (`drive_frames`) manda um quadro por
  tecla a cada 40 ms (70 ms no 2.4G) em modo cor por tecla. Precisa do firmware v6 e do app aberto.
  Quadros não disparam o salvamento na flash.
  Camadas (decisão do usuário, 2026-12-19, trocou a regra de "um efeito por vez"): a lista de efeitos
  é uma pilha, a de cima prevalece, cada uma com olho, opacidade, brilho e velocidade.
  `KeyboardSettings::plan()` decide o envio: uma camada visível de efeito do firmware vai direto ao
  teclado (funciona sem o app); duas ou mais, ou um efeito do app, o app mistura (`layers.rs`) e manda
  quadros (firmware v6 e app aberto). Efeitos reativos só funcionam sozinhos. "Onda com degradê"
  (`wave.rs`, número `0x61`, só do app) tem degradê editável; sem firmware v6 vira a Onda do firmware.
  Sem configuração guardada, o primeiro uso cria essa onda arco-íris. O rodapé de perfil
  (Iluminação e Remapeamento) grava sozinho no perfil em uso (cria "Perfil N" na primeira edição).
  Minigames (Extras > Minigames; decisões e a opção de rodar no firmware em `docs/MINIGAMES.md`):
  `minigame.rs` é a base (tela em índices de paleta, botões, repetição, trait `Game`), `gmblock.rs` o
  GMblocK (campo 10×16, casas de 8 px alinhadas aos blocos 4×4 de 2 cores do vídeo; nome e visual
  próprios, não usar "Tetris" nem nomes parecidos), `games_page.rs` a aba. O jogo roda no app; o
  worker (`drive_game`) manda os quadros pelo vídeo (firmware v6+, só cabo), pausa as trocas de tela
  enquanto isso e devolve a tela ao sair da aba ou após 30 s sem quadro novo. Teclas pelo gancho,
  engolidas só com o jogo rodando e o app em foco.
  Relógios: `clock.rs` desenha as 12 horas em 12 a 72 quadros e o worker (`drive_clock`)
  escolhe o quadro da hora; a hora é aproximada. O relógio do firmware são imagens que só o
  comando `0x24` regrava, sem volta: não enviar (`docs/PESQUISA_HARDWARE.md`).
  Atalhos: `shortcuts.rs` (modelo) e `hotkey.rs` (registro no Windows); aparecem na página Tela.
  Integração com o Claude Code: `ipc.rs` é o named pipe (uma instância só; recebe
  `event`/`show`), `hooks.rs` instala/remove os hooks em `~/.claude/settings.json` (só os
  nossos, com backup), `autoswitch.rs` decide quando trocar a tela (intervalo mínimo, só o
  último estado vale), `claude.rs` tem os estados e `%APPDATA%\gmk87-claude\settings.json`,
  `tray.rs` é o ícone da bandeja. A página Hooks é uma loja (`hooks_page.rs`, cartões com a tela de
  demonstração). Hook do Spotify: `nowplaying.rs` lê a sessão de mídia do Windows (sem login) numa
  thread e manda quadros ao worker como vídeo ao vivo (`Request::LiveFrame`, paleta própria; firmware
  v6, cabo); o minigame tem prioridade e um evento do Claude Code o pausa por 10 s. Discord: "Em breve"
  (precisa da API local do Discord, com app do usuário). `gmk87-claude event <estado>` é o que os hooks chamam.
  Tela de status: `statusline.rs` (comando da status line + instalação, encadeando a status
  line anterior), `status.rs` (números de uso e desenho 240×135), `font.rs` (fonte 5×7).
  Animações: `mascot.rs` desenha o mascote de pixel do Claude Code em código. Mudou a arte?
  Rode `target/debug/gmk87-claude.exe export-anim assets/anim` e confira
  `assets/anim/claude-quadros.png`.
  A fonte da interface não tem setas (`←`, `→`, `◀`): use `<`, `>` ou texto.

Ícone: `assets/icon/make_icon.py` gera `.ico`/`.png`; os `build.rs` do app e da CLI embutem
ícone e metadados com `winresource` (precisa do `rc.exe` do Windows SDK). O runtime C é
estático (`.cargo/config.toml`), então o `.exe` roda sem instalar nada.

## Comandos

```
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo run -p gmk87-cli -- --sim info
cargo run -p gmk87-cli -- --sim upload --slot0 a.gif --slot1 b.png
cargo run -p gmk87-app -- --sim --slot0 assets/test/ball40.gif
target/debug/gmk87-claude.exe event working   # manda um estado para o app aberto
```

Instalar hooks ou status line muda o `~/.claude/settings.json` do usuário: só com o OK dele.
Os hooks já estão instalados e apontam para `%LOCALAPPDATA%\Programs\gmk87-claude\`, então
**cada comando desta sessão abre o app real** em segundo plano. Para testar o simulador sem
disputar o pipe com ele, use `GMK87_PIPE` (vale para o app e para `event`/`statusline`):

```
$env:GMK87_PIPE='gmk87-teste'; target/debug/gmk87-claude.exe --sim
```

Modo ao vivo (`cargo-watch`, instalado em 2026-12-18 a pedido do usuário): recompila e reabre o
simulador a cada arquivo salvo em `crates/`. O usuário costuma deixar rodando numa janela própria
para ver as mudanças; abra assim (troque `luzes` pela página em que estiver mexendo):

```
$env:GMK87_PIPE='gmk87-teste'; cargo watch -w crates -x 'run -p gmk87-app -- --sim --page luzes'
```

Com ele aberto, o `target\debug\gmk87-claude.exe` está em uso: os testes e o clippy rodam, mas um
`cargo build` do app pode esbarrar nele.

O simulador grava a cópia do envio em `sent-sim` e os ajustes em `settings-sim.json`, separados do app
real. Feche o
`gmk87-claude.exe` de `target` antes de compilar (o Windows trava o `.exe` em uso).

`upload` (e "Enviar" no app) no teclado real **apaga todas as imagens gravadas**, que não
podem ser lidas de volta. Não rode sem o usuário pedir.

## Limitação: só por cabo USB

**Exceção:** com o firmware do projeto, o app troca de tela também pelo 2.4G (VIA `0x04`,
`gmk87-proto/src/project.rs`, `Conn::Project` no `worker.rs`; só muda a RAM do teclado). Enviar imagens
também funciona com ele (v3 em diante); acertar a hora, não. O resto desta seção vale para o original.

Enviar imagens, trocar a tela e acertar a hora só funcionam com o teclado no **cabo USB**. O
receptor 2.4G (`320F:5088`) expõe a interface `0xFF1C`, mas não respondeu ao `0x01` nos testes
de 2026-12-15 (PROTOCOLO.md §8); Bluetooth não expõe a interface. Não envie comandos pelo
receptor sem o usuário pedir.

## Regras do protocolo (não negociáveis)

- Enviar **só** as sequências capturadas do app oficial (PROTOCOLO.md §4.1). Nunca `0x00`,
  nunca `0x23` fora da sessão de envio, nunca fechar/reabrir para "reviver", nunca reenviar
  um comando sem ACK (PROTOCOLO.md §5).
- Toda escrita é **ler → modificar → gravar**. Bytes desconhecidos da config são preservados.
- Mudou algo na montagem de pacotes ou nas sequências? Os testes em
  `crates/gmk87-proto/tests/` comparam byte a byte com capturas reais
  (`tests/fixtures/*.txt`). Eles devem continuar passando; não edite as fixtures para fazer um
  teste passar.
- Fatos novos sobre o protocolo vão para `docs/PROTOCOLO.md`, com a fonte. O que não foi
  confirmado fica em §8 ("Em aberto").

## Convenções

- Rust 2021, toolchain stable, alvo `x86_64-pc-windows-msvc`.
- Erros da lib com `thiserror` (`gmk87_proto::Error`); `anyhow` só nos binários.
- Logs com `tracing`. Pacotes em hex no nível `trace`. A CLI grava em
  `%APPDATA%\gmk87-claude\logs\`.
- Textos para o usuário e documentação em português; identificadores de código em inglês.
- As animações usam o mascote do Claude Code, por decisão do usuário (uso pessoal no teclado
  dele; não inventar personagens). É marca da Anthropic: não distribuir o app publicamente com
  ele sem rever isso.

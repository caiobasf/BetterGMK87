# GMK87 Screen

App para Windows que personaliza o teclado **Zuoya GMK87**: luzes RGB e efeitos, função das teclas e
a telinha (240×135). Na tela, ele grava várias imagens e GIFs, troca entre eles na hora (por botão,
atalho ou pelo estado do Claude Code), mostra relógios e acerta a hora. É um `.exe` só, feito em
Rust, sem instalador.

![Página Luzes, com o teclado desenhado e os efeitos](assets/interface.png)

> Projeto pessoal, sem afiliação com a Zuoya ou a Anthropic. O protocolo foi levantado a partir
> de capturas USB do app oficial. Com o firmware original, o app envia à tela somente as sequências
> capturadas.

- [Requisitos](#requisitos)
- [Como funciona](#como-funciona)
- [Interface](#interface-gmk87-claudeexe)
- [Linha de comando](#linha-de-comando-gmk87exe)
- [Compilar](#compilar)

## Requisitos

- Windows 10 ou 11, 64 bits.
- GMK87 ligado **pelo cabo USB**. Com o firmware original, pelo receptor 2.4G e pelo Bluetooth a
  tela não é configurável.
- Com o firmware modificado deste projeto (`firmware/`), a troca de tela, inclusive a automática do
  Claude Code, e o envio de imagens e GIFs funcionam também pelo receptor 2.4G. Só os quadros que
  mudaram são regravados: cerca de 1 s por quadro de animação e 9 s por foto. Acertar a hora ainda
  não funciona com ele.
- Firmware até a V0105. Os mais novos usam outro formato de configuração, e o app se recusa a
  gravar neles.
- Não deixe o app oficial aberto ao mesmo tempo: os dois falariam com a mesma interface.

### O que funciona em cada firmware

| Recurso | Original (V0105), no cabo | Projeto v5 | Projeto v6 | Projeto v7 | Projeto v8 |
|---|---|---|---|---|---|
| Telas, GIFs e troca de tela | sim | sim, também sem cabo | sim, também sem cabo | sim, também sem cabo | sim, também sem cabo |
| Efeitos, brilho, velocidade e cor | sim | sim, também sem cabo | sim, também sem cabo | sim, também sem cabo | sim, também sem cabo |
| Arco-íris nos efeitos | sim | não | sim | sim | sim |
| Cor por tecla e degradês | não | não | sim | sim | sim |
| LED lateral | na config, pelo cabo | não | não | sim, também sem cabo | sim, também sem cabo |
| Relógio do teclado personalizado | não | não | não | sim, também sem cabo | sim, também sem cabo |
| Trocar a função das teclas | não | sim, também sem cabo | sim, também sem cabo | sim, também sem cabo | sim, também sem cabo |
| Acertar a hora | sim | não | não | não | sim, também sem cabo |
| Vídeo na tela | não | não | só no cabo, ainda sem uso no app | só no cabo, ainda sem uso no app | só no cabo, ainda sem uso no app |
| Ajustes, teclas e macros salvos no teclado | só as luzes, na config | não | não | não | sim |
| Macros pelo app | não | não | não | não | sim, também sem cabo |
| Atualizar firmware pelo app, com volta | não | não | não | não | só no cabo |

A **v9** é a v8 com a **bateria**: o app mostra a porcentagem e se está carregando, no cabo e sem fio
(comando `04 28`, que lê as mesmas variáveis que o firmware usa para desenhar o ícone de bateria).
Antes dela, o app só sabe que está no cabo.

A **v6, a v7, a v8 e a v9 só foram testadas no simulador**: nunca foram gravadas num teclado. Os controles de luzes e de teclas
também foram conferidos só no simulador. As versões e a situação de cada uma estão em
[`firmware/VERSOES.txt`](firmware/VERSOES.txt).

## Como funciona

```
 Claude Code ── hooks ──> gmk87-claude event ── named pipe ──┐
                                                             v
 você ── janela, atalhos, bandeja ──────────────────────> interface
                                                             │ pedidos
                                                             v
                                                      thread do teclado
                                                             │ USB HID
                                                             v
                                                      GMK87 (memória + tela)
```

### Partes do projeto

| Pasta | O que é |
|---|---|
| `crates/gmk87-proto` | Biblioteca do protocolo: pacotes, configuração, envio e conversão de imagens, luzes, teclas e vídeo. Tem um teclado simulado para os testes |
| `crates/gmk87-app` | A interface (`gmk87-claude.exe`): luzes, teclas, telas, relógios, atalhos, bandeja e integração com o Claude Code |
| `crates/gmk87-cli` | A linha de comando (`gmk87.exe`) |
| `firmware/remendos` | O que o projeto acrescenta ao firmware V0111 (volta ao original, tela sem cabo, luzes e vídeo) e o montador da imagem |
| `firmware/ferramentas` | Análise, simulador do firmware, cópia dos desenhos originais e o **gravador**. Só o gravador e `tela confirmar`/`tela voltar` gravam no teclado, e podem inutilizá-lo |
| `assets` | Ícone, animações, cores dos efeitos e imagens de teste |

### Gravar imagens

1. Cada imagem ou quadro de GIF é redimensionado para 240×135 e convertido para RGB565 (2 bytes
   por pixel). Cada quadro ocupa 64 KB na memória do teclado, onde cabem **90**.
2. O app junta os quadros de todas as telas em uma sequência só.
3. O teclado apaga a memória, recebe os quadros em pacotes pequenos e confirma o recebimento.
   Por isso 90 quadros levam cerca de 4 minutos.

### Trocar de tela sem reenviar

O teclado só conhece dois "slots", mas o segundo começa logo depois do último quadro do
primeiro. Mudando apenas essas contagens na configuração, o app faz a tela mostrar **qualquer
trecho** da memória:

```
quadros:   0 ..... 7 | 8 ..... 16 | 17 | 18 ............. 89
telas:     GIF A     | GIF B      | foto | relógio (72 quadros)

mostrar a foto: slot 1 começa no quadro 17 e tem 1 quadro
```

Nenhuma imagem é enviada, então a troca leva cerca de 0,1 s. Os relógios usam a mesma ideia: cada
quadro é um horário, e o app avança para o quadro certo. Sem o app aberto, o teclado só alcança o
relógio original e os dois trechos configurados por último.

### Cuidados com o teclado

- Só uma thread fala com o teclado, um pedido por vez.
- Toda gravação de configuração lê o estado atual, muda só o necessário e preserva o resto.
- Comando sem confirmação vira erro; o app não fica repetindo.
- Os testes comparam byte a byte o que o app envia com capturas reais do app oficial.

## Interface (`gmk87-claude.exe`)

![Ícone](assets/icon/gmk87-claude.png)

Abra o `gmk87-claude.exe`. À esquerda fica a barra com o aparelho conectado e as páginas: as do
**Teclado** (Luzes, Teclas, Macros, Telas, Perfis) e **Extras**. Em **Luzes** e **Teclas**, o teclado
aparece desenhado como o de verdade (rebaixos por grupo, Esc e Enter brancos, a tela e o botão
giratório na peça prateada); clicar na tela desenhada abre a página **Telas**.

### Extras

- **Testar o teclado:** cada tecla apertada afunda no desenho. **Testar teclado** começa o teste:
  as teclas testadas ficam verdes no desenho e, com o firmware do projeto v6 em diante, no teclado;
  o botão giratório conta apertar e girar para os dois lados. O Fn não é testado (o computador não
  o recebe). Com o app em foco, o Windows não recebe as teclas durante o teste. No fim, desenho e
  teclado fazem um arco-íris e as luzes voltam a ser as de antes.
- **Typing test:** palavras comuns em português ou inglês, por tempo (15 a 120 s) ou por número de
  palavras, com WPM, precisão, gráfico e recorde de cada modo.
- **Minigames:** em breve.

### Sem teclado e escolha do dispositivo

Enquanto nenhum teclado é reconhecido, as páginas do teclado ficam apagadas e não mostram nenhum
ajuste: só o motivo (não encontrado, dormindo no 2.4 GHz, interface errada) e o botão **Selecionar
dispositivo**. O mesmo botão abre ao clicar no cartão do aparelho, no alto da barra.

A lista mostra os aparelhos HID ligados (marque **Mostrar todos** para ver os que não parecem
teclado), com VID:PID e as interfaces que o app sabe usar: a da tela (`0xFF1C`) e a VIA (`0xFF60`).
Escolhido um, o app só fala com ele, e a escolha fica salva; **Automático** volta a procurar o GMK87
sozinho, pelo cabo ou pelo receptor.

### Luzes

Duas abas: **Animações** e **LED lateral**. Em Animações fica a sua lista: **+ Adicionar animação** abre os
18 tipos (cada um numa miniatura animada, com as cores tiradas do próprio firmware rodando no
simulador; o ritmo da prévia é aproximado). Só uma animação fica no teclado por vez: clicar numa a
usa e mostra a configuração dela, que fica guardada com ela. Sem nenhuma animação, o teclado fica
apagado. Acima, **Cor do teclado** deixa o desenho preto ou branco; as teclas apertadas no teclado de
verdade afundam no desenho e o botão giratório gira junto. Ao lado ficam
**Brilho**, **Velocidade** e a cor: uma só ou arco-íris. Alguns efeitos usam sempre as próprias cores.
Nos efeitos, o teclado usa a mais próxima das 256 cores que conhece.

Em **Cor por tecla**, escolha a cor e clique ou arraste sobre as teclas. Há botões para pintar todas,
WASD, setas, fileira F, números ou letras.

**Degradê:** ainda em Cor por tecla, escolha um pronto (Arco-íris, Pôr do sol, Oceano, Fogo, Aurora,
Doce) ou monte o seu com 2 a 4 cores (botão direito tira uma cor), a direção (horizontal, vertical,
diagonal ou do centro) e se inverte. A faixa mostra o resultado; **Aplicar em todas** ou num grupo
pinta cada tecla com a cor do lugar dela. As cores ficam paradas.

**LED lateral** (os 3 LEDs embaixo do Page Down; clicar nele no teclado desenhado leva aos ajustes):
Fixo, Respiração, Onda, Arco-íris girando ou Apagado, com brilho e uma cor ou arco-íris. No modo
fixo com uma cor, o brilho é o das teclas. Muda na hora só com o firmware do projeto **v7**; nas
outras versões do projeto a escolha fica guardada (no teclado, Fn+Page Up troca o modo e Fn+Page
Down, a cor). No firmware original vai na config, pelo cabo, e pode só aparecer depois de religar.

### Teclas

Clique em uma tecla, ou no botão giratório, e escolha o que ela faz, com e sem Fn. Um ponto marca as
trocadas; dá para restaurar uma ou todas. A tecla Fn não pode ser trocada.

**Macros:** a página Teclas lista as 16 macros do teclado; cada uma digita um texto (letras sem acento,
números e sinais). Com a v8, **Gravar macros** manda as novas, e "Macro N" aparece na lista de funções
de cada tecla. Macros com ações além de texto (teclas apertadas, esperas) ficam como estão, a menos que
sejam trocadas por texto.

Com a **v8**, luzes, LED lateral, cor por tecla, teclas trocadas e macros são salvos no próprio teclado
uns segundos depois da última mudança e ficam ao desligar; a página mostra quando foi salvo. Com as
versões anteriores do projeto, luzes e teclas ficam só na memória temporária do teclado e se perdem ao
desligar. O app guarda as escolhas e as manda de novo quando o teclado reconecta, então precisa estar
aberto (pode ser na bandeja). No firmware original, as luzes são gravadas no teclado.

### Telas

**Mostrar agora** troca entre o relógio do teclado e cada tela gravada (~0,1 s). **Sincronizar hora**
grava a hora do PC. No mesmo cartão fica o botão **Enviar para o teclado**; se não der para enviar,
a dica dele está o motivo (por exemplo, telas somando mais de 90 quadros). Durante o envio, o andamento
aparece no cartão.

Cada imagem ou GIF (GIF, PNG, JPG ou BMP) vira uma tela. Use **Adicionar imagens ou GIFs…** ou
arraste os arquivos para a janela; soltar sobre uma tela troca a imagem dela. Dá para dar nome,
mudar a ordem, ajustar a velocidade de cada GIF e remover.

- O teclado guarda **90 quadros no total**, somando todas as telas: 90 imagens paradas, ou 5
  GIFs de 18 quadros, por exemplo. Com **Reduzir GIFs** marcado, o app escolhe quadros
  espaçados por igual para caber.
- **Ajuste:** *Preencher* (corta as bordas), *Imagem inteira* (faixas pretas) ou *Esticar*.
- **Ajustar…** (em cada tela): zoom, posição (arrastando na prévia; roda do mouse para o zoom), giro
  de 90°, espelho e, nos GIFs, o trecho que vai para o teclado (do quadro X ao Y). O que fica fora do
  trecho não gasta quadros.
- Depois de um envio, o app lembra das telas: na próxima vez a lista já abre com elas, e você
  só acrescenta ou tira. Se outro programa regravar o teclado, só as duas primeiras partes da
  memória ficam disponíveis, como "Tela 1" e "Tela 2", até o próximo envio.
- O teclado sozinho só conhece o relógio original e dois trechos da memória. Para ver as outras
  telas, use **Mostrar agora** ou um atalho, com o app aberto.

### Relógios

**Relógio do teclado:** o relógio de fábrica, o único que marca os minutos, com outro visual. O app
parte da cópia dos desenhos originais (`backup\desenhos-originais\sistema_000000.bin`, feita com o
firmware do projeto v5; na primeira vez, **Abrir a cópia dos desenhos…**) e troca a paleta de todos
os desenhos (fundo, números, ícones, bateria): Original, Grafite, Âmbar, Terminal, Meia-noite, Vinho,
Papel, Laranja ou cores suas. Os algarismos podem ficar como os originais, só em contorno, com
sombra, em sete segmentos ou em pixels grandes. A prévia mostra a hora de agora. **Salvar arquivo…**
grava a cópia nova (e uma prévia em PNG).

**Gravar no teclado** (e **Voltar ao original**, que regrava a cópia de fábrica) só funciona com o
firmware do projeto **v7**, pelo cabo ou pelo 2.4 GHz: regrava as 4 páginas dos desenhos do sistema,
conferindo cada uma por CRC; quadros das telas e abertura não mudam. Leva por volta de 1 minuto sem
fio; se for interrompido, é só gravar de novo.

A aba Relógios tem só o relógio do teclado, que não gasta quadros das telas, com **Mostrar o relógio
agora** e **Sincronizar hora**.

### Firmware e cópias de segurança

A página **Firmware** mostra o que está no teclado e as cópias guardadas no computador, em
`%APPDATA%\gmk87-claude\firmware\copias`. **Fazer cópia de segurança** (firmware do projeto conectado)
lê a flash inteira do chip (os dois bancos de firmware, a config, as teclas e os pareamentos, com a
área de dados lida duas vezes) e os desenhos do relógio, e guarda tudo com um `manifesto.json`. Cada
firmware achado é conferido pelo CRC32 de dentro da imagem e identificado por ele: V0105, V0111,
versões do projeto ou "desconhecido". Cada teclado pode ter vindo com outra versão de fábrica, e uma
desconhecida é guardada como de fábrica. Nada é gravado no teclado.

**Importar de uma pasta…** junta uma cópia já feita (por exemplo `backup\v0105` e
`backup\desenhos-originais`). Uma cópia só vale enquanto os arquivos baterem com o manifesto; o
quadro **Proteção** diz o que já está guardado.

Sem uma cópia conferida dos desenhos do relógio, o app não deixa gravar o relógio do teclado.

**Atualizar firmware** (com a v8 no teclado, pelo cabo): mostra a versão em uso e a do outro banco, e
**Gravar firmware…** escolhe um `.bin`, confere a imagem e pede para digitar GRAVAR. Só libera com
uma cópia de segurança com o firmware de fábrica e a flash, e com a versão atual confirmada. A nova
reinicia em teste: **Confirmar esta versão** a deixa ficar; desligar antes (ou **Voltar à
anterior**) volta à versão de antes. Gravar um firmware de fábrica também é possível, mas ele fica
sem volta e apaga o outro banco ao ligar. A primeira instalação da v8 (ou da v9) é feita pelo
assistente da página **Atualizações**, em etapas: cópia de segurança, volta ao firmware de fábrica,
desligar e ligar o teclado (a única etapa manual), gravar e testar. O
firmware de fábrica não deixa ler o chip: a cópia é feita depois da primeira instalação do firmware
do projeto, enquanto o de fábrica continua no outro banco. A flash contém as chaves de pareamento:
não compartilhe essas cópias.

### Atalhos

Combinações que funcionam em qualquer programa: próxima tela, tela anterior, relógio do teclado
ou uma tela específica. O padrão é **Ctrl+Alt+K** para a próxima tela. Letras e números precisam
de Ctrl ou Alt; F1 a F24 podem ser usadas sozinhas. Se outro programa já usa a combinação, o app
avisa ao lado.

A tela escolhida por **Mostrar agora** ou por atalho fica até o Claude mudar de estado. Depois de
um atalho, o app ainda espera pelo menos 30 s para trocar.

### Sobre o envio

- **O envio apaga todas as imagens do teclado**, e o teclado não deixa ler imagens de volta.
  Guarde seus arquivos (a biblioteca serve para isso).
- Leva cerca de **2,7 s por quadro** (36 quadros ≈ 1 min 40 s; 90 ≈ 4 min). Primeiro o teclado apaga a
  memória (barra parada em "Apagando a memória…"), depois os quadros são enviados.
- Dá para cancelar só na confirmação, antes de começar. Durante o envio a janela não fecha:
  não desconecte o teclado até aparecer "Envio: pronto".

### Biblioteca

Painel à direita na página **Telas**, guardado em `%APPDATA%\gmk87-claude\library`. Use
**Guardar** em uma tela, ou arraste arquivos para o painel. **+** põe o arquivo na lista.

### Animações do mascote do Claude

![Quadros das animações](assets/anim/claude-quadros.png)

O app traz o mascote de pixel do Claude Code animado, em duas cenas de 16 quadros: **martelando**
(bate numa bigorna, fecha os olhos na batida e solta faíscas) e **parado** (respira, pisca e
balança os braços, com brilhos em volta). O botão **Adicionar o mascote às telas**, na página
**Claude Code**, põe as duas na lista. Se forem as telas 1 e 2, já combinam com o padrão da
integração. As duas somam 32 quadros. Os GIFs também estão em [`assets/anim/`](assets/anim/).

> O mascote é da Anthropic. Este é um projeto pessoal, para uso no próprio teclado.

### Integração com o Claude Code

A tela pode mostrar o que o Claude Code está fazendo. Na página **Claude Code**:

1. Escolha o que a tela mostra em cada estado: **Trabalhando**, **Esperando você** (o Claude
   pediu permissão) e **Parado**. O padrão é tela 1, tela 2 e tela 2. "Não mudar" deixa a
   tela como está.
2. Clique em **Instalar hooks**. O app acrescenta os hooks dele ao
   `%USERPROFILE%\.claude\settings.json` (o arquivo anterior fica em
   `settings.json.gmk87-backup`) sem mexer no resto. Valem para as sessões que começarem
   depois. **Remover** tira só os hooks do app.

Os hooks chamam `gmk87-claude.exe event <estado>`, que entrega o estado ao app aberto. Se o
app não estiver aberto, ele abre sozinho em segundo plano, só com o ícone na bandeja.
Com a integração, atalhos ou um relógio do app em uso, fechar a janela esconde o app na bandeja;
para sair de vez, use **Sair** no menu do ícone.

- **Intervalo mínimo** (padrão 10 s): tempo mínimo entre duas gravações no teclado. Se o
  estado mudar várias vezes nesse tempo, só o último vale e é gravado quando o intervalo
  acabar.
- Se você interromper o Claude com Esc, o Claude Code não avisa; a tela continua em
  "trabalhando" até o próximo evento.
- Não mova o `.exe` depois de instalar os hooks (eles apontam para o caminho dele). Se
  mover, clique em **Reinstalar**. Evite pastas com espaço no caminho.

### Tela de status (contexto e uso)

Na página **Claude Code**. A imagem mostra três barras: **contexto** usado,
limite de **5 horas** e limite de **7 dias** (com o horário ou a data em que cada limite
zera). Verde abaixo de 70%, amarelo até 90%, vermelho acima.

1. Clique em **Instalar status line**. O app vira a status line do Claude Code (mostra
   "GMK87 · contexto 42% · 5h 13% · 7d 30%" no terminal) e recebe os números a cada
   resposta. Se você já tinha uma status line, ela é guardada e continua aparecendo.
2. Envie as telas por este app pelo menos uma vez, deixando 1 quadro livre: ele guarda uma
   cópia para reenviar tudo junto com o status.
3. Marque **Manter uma tela de status no teclado**. Ela entra como mais uma tela.

Como todo envio regrava tudo, o status é enviado raramente: quando o Claude termina uma tarefa,
se passou o intervalo (padrão 30 min) e algum número mudou 2 pontos ou mais. O envio leva
~2,7 s por quadro gravado. **Enviar status agora** manda na hora.

- Os limites de 5 horas e 7 dias só aparecem nos planos Pro e Max, depois da primeira
  resposta da sessão.
- O contexto é medido até o ponto em que o Claude Code compacta a conversa sozinho.
- A status line aparece no Claude Code do terminal; ainda não se sabe se o app desktop e as
  extensões de IDE a executam.

### Opções de linha de comando

```
gmk87-claude.exe [--sim | --sim-ausente] [--background] [--page NOME] [--slot0 ARQUIVO] [--slot1 ARQUIVO] [-v | -vv]
gmk87-claude.exe event working|waiting|idle
gmk87-claude.exe hooks status|install|remove
gmk87-claude.exe statusline [status|install|remove]
gmk87-claude.exe export-relogio SISTEMA.bin SAIDA.png
```

- `--sim`: usa um teclado simulado (nada é gravado), bom para experimentar. Os ajustes ficam em
  `settings-sim.json`, separados dos seus.
- `--sim-ausente`: simulado, mas sem teclado até escolher um dispositivo (para ver a tela vazia).
- `export-relogio`: folha com as prévias do relógio do teclado, uma linha por paleta e uma coluna
  por estilo de algarismo. Só lê a cópia dos desenhos.
- `--background`: abre só na bandeja, sem janela.
- `--page`: página inicial, pelo nome no menu (ex.: `--page Teclas`).
- `event`: manda um estado ao app (é o que os hooks usam).
- `statusline`: sem argumento, é o comando da status line (lê o JSON do Claude Code no
  stdin). Com `status`, `install` ou `remove`, faz o mesmo que os botões do painel.
- `hooks`: o mesmo que os botões do painel, apontando para o `.exe` que rodou o comando.
  Mostra a resposta só com a saída redirecionada (ex.: `gmk87-claude hooks status | Out-String`),
  porque o `.exe` não tem janela de console.
- `--slot0`, `--slot1`: já abre com essas imagens na lista. Nada é enviado sem confirmar.
- `-v`, `-vv`: log mais detalhado (`-vv` grava os pacotes USB em hex).

Dica: deixe o `.exe` numa pasta fixa (ex.: `%LOCALAPPDATA%\Programs\gmk87-claude`) e instale
os hooks a partir dela, para não depender da pasta de compilação.

## Linha de comando (`gmk87.exe`)

Faz o mesmo que a interface, para scripts e testes.

```powershell
gmk87 list                 # interfaces HID do fabricante (não abre nada)
gmk87 info                 # lê o estado do teclado (só leitura)
gmk87 time                 # grava a hora do PC
gmk87 show clock           # ou slot0 / slot1 (também 0, 1, 2)
gmk87 backup pasta         # salva config, teclas e macros (só leitura, sem as imagens)
gmk87 upload --slot0 gato.gif --slot1 logo.png
gmk87 upload --slot0 longo.gif --fit-frames --delay 80 --fit contain
gmk87 upload --slot0 a.gif --preview pasta   # só salva os quadros convertidos em PNG
```

`upload` pede confirmação (use `--yes` em scripts) e mostra o progresso. Qualquer comando
aceita `--sim` para rodar sem teclado.

## Logs

Os dois programas gravam em `%APPDATA%\gmk87-claude\logs\` (um arquivo por dia:
`gmk87-claude.log.*` para a interface e `gmk87.log.*` para a CLI). Com `-vv`, o log também
registra cada pacote USB enviado e recebido, em hex.

## Compilar

Precisa do Rust estável com o alvo `x86_64-pc-windows-msvc` e do Visual Studio Build Tools
(compilador C++ e Windows SDK, que traz o `rc.exe` para o ícone).

```powershell
cargo build --release
```

Os binários ficam em `target\release\`: `gmk87-claude.exe` (interface) e `gmk87.exe` (CLI).
O runtime C vai embutido (`.cargo/config.toml`), então basta copiar o `.exe`.

Para desenvolver:

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo run -p gmk87-app -- --sim --slot0 assets/test/ball40.gif
```

As ferramentas de firmware ficam fora do workspace. Para montar a imagem e testá-la sem teclado:

```powershell
python firmware/remendos/monta.py firmware/oficial/v0111/gmk87_v0111.bin imagem.bin
cargo run --release --manifest-path firmware/ferramentas/simulador/Cargo.toml -- firmware/oficial/v0111/gmk87_v0111.bin imagem.bin
```

As prévias em `assets/luzes/efeitos.png` saem de `simulador --luzes IMAGEM SAIDA VELOCIDADE ARCOIRIS COR`
e de `firmware/ferramentas/luzes_png.py`.

O ícone é gerado por `assets/icon/make_icon.py` (só biblioteca padrão do Python).

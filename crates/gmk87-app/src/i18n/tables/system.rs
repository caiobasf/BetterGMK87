//! Traduções: system.

pub const TABLE: &[(&str, &str, &str)] = &[
    ("Atualizar o firmware", "Update the firmware", "更新固件"),
    ("Cópia de segurança", "Backup", "备份"),
    ("Ler de novo", "Read again", "重新读取"),
    ("Simulado", "Simulated", "模拟"),
    ("Nenhum teclado", "No keyboard", "没有键盘"),
    ("Em dia", "Up to date", "已是最新"),
    ("Importar…", "Import…", "导入…"),
    // --- Página Atualizações: topo ---
    ("No teclado", "On the keyboard", "键盘上"),
    ("Mais recente", "Latest", "最新"),
    ("pelo 2.4 GHz", "over 2.4 GHz", "通过 2.4 GHz"),
    ("pelo cabo", "over the cable", "通过 USB 数据线"),
    (
        "Firmware do projeto, {link}",
        "Project firmware, {link}",
        "项目固件，{link}",
    ),
    ("Fábrica", "Factory", "出厂"),
    (
        "Firmware original, pelo cabo",
        "Original firmware, over the cable",
        "原厂固件，通过 USB 数据线",
    ),
    (
        "Sem teclado de verdade",
        "No real keyboard",
        "没有真实键盘",
    ),
    (
        " · ainda não testada num teclado",
        " · not yet tested on a keyboard",
        " · 尚未在键盘上测试",
    ),
    (
        "Versão nova em teste",
        "New version on trial",
        "新版本测试中",
    ),
    (
        "Atualização disponível",
        "Update available",
        "有可用更新",
    ),
    ("Sem teclado", "No keyboard", "无键盘"),
    (
        "Ainda não verificado",
        "Not checked yet",
        "尚未检查",
    ),
    ("Verificado às {time}", "Checked at {time}", "检查于 {time}"),
    ("Verificar agora", "Check now", "立即检查"),
    // --- Atualizar ---
    ("lendo…", "reading…", "读取中…"),
    ("Bancos: {error}", "Banks: {error}", "存储区：{error}"),
    (
        "O outro banco não tem firmware íntegro: sem volta.",
        "The other bank has no intact firmware: there is no way back.",
        "另一个存储区没有完好的固件：无法恢复。",
    ),
    (
        "{name} instalada e em teste",
        "{name} installed and on trial",
        "{name} 已安装，测试中",
    ),
    (
        "Use o teclado um pouco e confira, antes de confirmar. Desligar o teclado sem confirmar volta à versão anterior.",
        "Use the keyboard for a while and check it before confirming. Turning the keyboard off without confirming goes back to the previous version.",
        "确认之前，请先用一会儿键盘并检查。未确认就关机，会恢复到上一版本。",
    ),
    (
        "todas as teclas, inclusive Fn e os atalhos com ela",
        "all the keys, including Fn and the shortcuts with it",
        "所有按键，包括 Fn 和 Fn 组合快捷键",
    ),
    (
        "luzes e LED lateral (página Luzes)",
        "lights and side LED (Lights page)",
        "灯光和侧边 LED（灯光页面）",
    ),
    (
        "a tela: troca de telas e o relógio",
        "the screen: switching screens and the clock",
        "屏幕：切换画面和时钟",
    ),
    (
        "o 2.4 GHz: tire o cabo, use pelo receptor e volte ao cabo",
        "2.4 GHz: unplug the cable, use it through the receiver, then plug the cable back in",
        "2.4 GHz：拔掉数据线，通过接收器使用，然后插回数据线",
    ),
    (
        "macros (Teclas > Macros)",
        "macros (Keys > Macros)",
        "宏（按键 > 宏）",
    ),
    (
        "Está tudo certo: confirmar",
        "All good: confirm",
        "一切正常：确认",
    ),
    ("Só pelo cabo", "Cable only", "仅限 USB 数据线"),
    ("Voltar à anterior", "Go back to the previous one", "恢复到上一版本"),
    (
        "A versão anterior liga quando o teclado for religado",
        "The previous version starts when the keyboard is turned off and on again",
        "键盘关机再开机后，将启动上一版本",
    ),
    (
        "{name} é a versão mais recente.",
        "{name} is the latest version.",
        "{name} 是最新版本。",
    ),
    (
        "Há uma versão mais nova: {name}.",
        "There is a newer version: {name}.",
        "有更新的版本：{name}。",
    ),
    ("Atualizar para {name}", "Update to {name}", "更新到 {name}"),
    (
        "Gravar outro arquivo…",
        "Flash another file…",
        "刷写其他文件…",
    ),
    (
        "Escolher um .bin; as versões do projeto estão no histórico abaixo",
        "Pick a .bin file; the project versions are in the history below",
        "选择一个 .bin 文件；项目版本在下方的历史中",
    ),
    (
        "Firmware do GMK87",
        "GMK87 firmware",
        "GMK87 固件",
    ),
    // --- Motivos para não gravar ---
    (
        "Precisa da v8 do projeto no teclado (veja o assistente ao lado)",
        "Needs project v8 on the keyboard (see the wizard next to this)",
        "键盘上需要先有项目 v8（见旁边的向导）",
    ),
    ("Ligue o cabo USB", "Plug in the USB cable", "请连接 USB 数据线"),
    (
        "Faça antes uma cópia de segurança (firmware de fábrica e flash)",
        "Make a backup first (factory firmware and flash)",
        "请先做备份（出厂固件和闪存）",
    ),
    (
        "Confirme ou desfaça a versão em teste antes",
        "Confirm or undo the version on trial first",
        "请先确认或撤销测试中的版本",
    ),
    // --- Arquivo recusado ---
    (
        "o CRC32 do arquivo é {file}, e o desta versão é {want}",
        "the file's CRC32 is {file}, and this version's is {want}",
        "文件的 CRC32 是 {file}，而此版本的是 {want}",
    ),
    (
        "Arquivo recusado: {error}",
        "File rejected: {error}",
        "文件被拒绝：{error}",
    ),
    ("desconhecido {crc}", "unknown {crc}", "未知 {crc}"),
    // --- Histórico ---
    (
        "Histórico de versões",
        "Version history",
        "版本历史",
    ),
    ("no teclado", "on the keyboard", "在键盘上"),
    ("não instalar", "do not install", "请勿安装"),
    (
        "Arquivo não encontrado em firmware\\projeto",
        "File not found in firmware\\projeto",
        "在 firmware\\projeto 中找不到文件",
    ),
    ("Gravar", "Flash", "刷写"),
    ("não testada", "not tested", "未测试"),
    // --- Confirmação da gravação ---
    ("GRAVAR", "FLASH", "刷写"),
    ("Gravar firmware?", "Flash firmware?", "刷写固件？"),
    (
        "Gravar {label} no banco livre do teclado.",
        "Flash {label} to the keyboard's free bank.",
        "将 {label} 刷写到键盘的空闲存储区。",
    ),
    (
        "Ao reiniciar, ela fica em teste: confira o teclado e confirme aqui. Desligar antes de confirmar volta à versão de agora.",
        "After restarting, it stays on trial: check the keyboard and confirm here. Turning it off before confirming goes back to the current version.",
        "重启后它处于测试状态：请检查键盘并在此确认。确认前关机，会恢复到当前版本。",
    ),
    (
        "Esta versão do projeto é anterior à v8: fica ativa na hora e não tem volta automática para outra versão de fábrica.",
        "This project version is older than v8: it becomes active right away and has no automatic way back to another factory version.",
        "此项目版本早于 v8：会立即生效，并且无法自动恢复到其他出厂版本。",
    ),
    (
        "Firmware de fábrica: fica ativo na hora, sem volta. Ao ligar, ele apaga o outro banco (a versão do projeto some) e pode zerar teclas e macros. A cópia de segurança continua no computador.",
        "Factory firmware: it becomes active right away, with no way back. When it starts, it erases the other bank (the project version disappears) and may reset keys and macros. The backup stays on the computer.",
        "出厂固件：会立即生效，无法恢复。启动时它会清除另一个存储区（项目版本会消失），并可能重置按键和宏。备份仍保留在电脑上。",
    ),
    (
        "Não tire o cabo nem desligue o computador durante a gravação. Isto pode inutilizar o teclado.",
        "Do not unplug the cable or turn off the computer while flashing. This could brick the keyboard.",
        "刷写期间请勿拔掉数据线，也不要关闭电脑，否则可能导致键盘无法使用。",
    ),
    (
        "Para gravar, digite {word}:",
        "To flash, type {word}:",
        "要刷写，请输入 {word}：",
    ),
    // --- Cópias de segurança ---
    (
        "Cópias de segurança:",
        "Backups:",
        "备份：",
    ),
    (
        "Junta a flash, firmwares e desenhos de uma pasta de cópia já feita",
        "Brings in the flash, firmwares and drawings from a folder of an existing backup",
        "从已有备份的文件夹中导入闪存、固件和图案",
    ),
    (
        "Cópia importada e conferida.",
        "Backup imported and verified.",
        "备份已导入并校验。",
    ),
    (
        "Não deu para importar: {error}",
        "Could not import: {error}",
        "无法导入：{error}",
    ),
    // --- Nomes das versões (HISTORY e identify_firmware) ---
    ("Projeto v8", "Project v8", "项目 v8"),
    ("Projeto v7", "Project v7", "项目 v7"),
    ("Projeto v6", "Project v6", "项目 v6"),
    ("Projeto v5", "Project v5", "项目 v5"),
    ("Projeto v4", "Project v4", "项目 v4"),
    ("Projeto v3", "Project v3", "项目 v3"),
    ("Projeto v2", "Project v2", "项目 v2"),
    ("Projeto v1b", "Project v1b", "项目 v1b"),
    ("Projeto v1", "Project v1", "项目 v1"),
    ("projeto v8", "project v8", "项目 v8"),
    ("projeto v9", "project v9", "项目 v9"),
    ("projeto v7", "project v7", "项目 v7"),
    ("projeto v6", "project v6", "项目 v6"),
    ("projeto v5", "project v5", "项目 v5"),
    ("projeto v4", "project v4", "项目 v4"),
    ("projeto v3", "project v3", "项目 v3"),
    ("projeto v2", "project v2", "项目 v2"),
    ("projeto v1b", "project v1b", "项目 v1b"),
    ("projeto v1", "project v1", "项目 v1"),
    ("V0111 (fábrica)", "V0111 (factory)", "V0111（出厂）"),
    ("V0105 (fábrica)", "V0105 (factory)", "V0105（出厂）"),
    // --- Resumos das versões ---
    (
        "Atualização pelo app (A/B): grava no banco livre e volta para qualquer versão íntegra. Ajustes salvos no teclado, hora também pelo 2.4 GHz, estado dos bancos e macros editáveis.",
        "Update from the app (A/B): flashes to the free bank and can go back to any intact version. Settings saved on the keyboard, time also over 2.4 GHz, bank status and editable macros.",
        "通过应用更新（A/B）：刷写到空闲存储区，并可恢复到任何完好的版本。设置保存在键盘上，2.4 GHz 下也能同步时间，可查看存储区状态，宏可编辑。",
    ),
    (
        "LED lateral na hora, regravação do relógio e dos ícones do sistema e proteção contra desenho estragado.",
        "Side LED applied instantly, rewriting of the clock and system icons, and protection against a corrupted drawing.",
        "侧边 LED 即时生效，可重新写入时钟和系统图标，并能防止图案损坏。",
    ),
    (
        "Luzes completas (cor por tecla e arco-íris) e vídeo na tela pelo cabo.",
        "Full lighting (per-key color and rainbow) and video on the screen over the cable.",
        "完整灯光（单键颜色和彩虹）以及通过数据线在屏幕上播放视频。",
    ),
    (
        "Leitura da memória de imagens, para copiar os desenhos originais.",
        "Reading of the image memory, to copy the original drawings.",
        "可读取图像存储器，用于备份原始图案。",
    ),
    (
        "F1-F12 em multimídia sem Fn; luzes e tela lidas da config de fábrica.",
        "F1-F12 as media keys without Fn; lights and screen read from the factory config.",
        "无需 Fn，F1-F12 即为多媒体键；灯光和屏幕读取出厂配置。",
    ),
    (
        "Envio de imagens e GIFs pelo 2.4 GHz e pelo cabo.",
        "Sending images and GIFs over 2.4 GHz and over the cable.",
        "可通过 2.4 GHz 和数据线发送图片和 GIF。",
    ),
    (
        "Comandos de confirmar e de voltar; primeira troca de tela pelo 2.4 GHz.",
        "Confirm and go-back commands; first screen switching over 2.4 GHz.",
        "新增确认和恢复命令；首次支持通过 2.4 GHz 切换画面。",
    ),
    (
        "Corrige a tecla Fn e os atalhos.",
        "Fixes the Fn key and the shortcuts.",
        "修复 Fn 键和快捷键。",
    ),
    (
        "Volta automática ao de fábrica, leitura do chip e troca de tela. A tecla Fn não funciona.",
        "Automatic return to the factory firmware, chip reading and screen switching. The Fn key does not work.",
        "自动恢复到出厂固件，可读取芯片和切换画面。Fn 键无法使用。",
    ),
    (
        "Atualização oficial da BOYI, base das versões do projeto. Não instalar direto: ao ligar, apaga o firmware guardado no outro banco.",
        "Official BOYI update, the base of the project versions. Do not install it directly: when it starts, it erases the firmware kept in the other bank.",
        "BOYI 官方更新，是项目各版本的基础。请勿直接安装：启动时会清除另一个存储区中保存的固件。",
    ),
    (
        "O que veio no teclado. Fica guardado no chip pelas versões do projeto até a v7 e nas cópias de segurança.",
        "What came on the keyboard. It is kept on the chip by the project versions up to v7 and in the backups.",
        "键盘出厂自带的版本。v7 及之前的项目版本会将它保留在芯片中，备份里也有一份。",
    ),
    // --- Assistente de instalação ---
    (
        "Instalar a {short} · uma vez só",
        "Install {short} · one time only",
        "安装 {short} · 只需一次",
    ),
    (
        "Depois da {short}, as atualizações são feitas daqui, com um clique. Para chegar nela, o teclado passa um momento pelo firmware de fábrica, o único que aceita receber outro.",
        "Once you have {short}, updates are done from here with one click. To get there, the keyboard briefly goes through the factory firmware, the only one that accepts another.",
        "装好 {short} 之后，更新只需在这里点一下。为了装上它，键盘会暂时回到出厂固件，因为只有出厂固件能接收其他固件。",
    ),
    (
        "Guarda no computador tudo o que está no chip, para poder voltar atrás.",
        "Saves everything on the chip to the computer, so you can go back.",
        "把芯片里的所有内容保存到电脑上，以便随时恢复。",
    ),
    (
        "Lendo o chip… não desconecte o teclado (uns 3 minutos).",
        "Reading the chip… do not disconnect the keyboard (about 3 minutes).",
        "正在读取芯片… 请勿断开键盘（约 3 分钟）。",
    ),
    (
        "Fazer cópia de segurança",
        "Make a backup",
        "开始备份",
    ),
    (
        "Este firmware não deixa ler o chip. Sem a cópia, a volta é o próprio firmware de fábrica, que continua guardado no outro banco.",
        "This firmware does not allow reading the chip. Without the backup, the way back is the factory firmware itself, which is still stored in the other bank.",
        "此固件无法读取芯片。没有备份时，恢复靠的是出厂固件本身，它仍保存在另一个存储区中。",
    ),
    (
        "Seguir sem cópia de segurança",
        "Continue without a backup",
        "不备份，继续",
    ),
    (
        "Voltar ao firmware de fábrica",
        "Go back to the factory firmware",
        "恢复到出厂固件",
    ),
    (
        "Marca o de fábrica para ligar na próxima vez. Nada é apagado, e o teclado segue funcionando até ser religado.",
        "Marks the factory one to start next time. Nothing is erased, and the keyboard keeps working until it is turned off and on again.",
        "标记下次启动出厂固件。不会删除任何内容，键盘在关机再开机之前仍可正常使用。",
    ),
    (
        "Ligue o teclado pelo cabo USB.",
        "Connect the keyboard with the USB cable.",
        "请用 USB 数据线连接键盘。",
    ),
    (
        "Voltar ao de fábrica",
        "Go back to factory",
        "恢复出厂固件",
    ),
    (
        "Conecte o teclado pelo cabo USB.",
        "Connect the keyboard with the USB cable.",
        "请用 USB 数据线连接键盘。",
    ),
    (
        "Desligar e ligar o teclado",
        "Turn the keyboard off and on",
        "键盘关机再开机",
    ),
    (
        "O firmware de agora não sabe reiniciar sozinho, e o teclado tem bateria: só tirar o cabo não basta.",
        "The current firmware cannot restart by itself, and the keyboard has a battery: just unplugging the cable is not enough.",
        "当前固件无法自行重启，而且键盘有电池：只拔掉数据线是不够的。",
    ),
    (
        "Esperando o teclado voltar com o firmware de fábrica…",
        "Waiting for the keyboard to come back with the factory firmware…",
        "正在等待键盘以出厂固件重新启动…",
    ),
    (
        "Esperando o teclado aparecer de novo no cabo…",
        "Waiting for the keyboard to show up on the cable again…",
        "正在等待键盘重新通过数据线出现…",
    ),
    ("tire o cabo", "unplug cable", "拔掉数据线"),
    ("chave em OFF", "switch OFF", "开关 OFF"),
    ("chave em ON", "switch ON", "开关 ON"),
    ("cabo de volta", "cable back in", "插回数据线"),
    ("Gravar a {short}", "Flash {short}", "刷写 {short}"),
    (
        "Cerca de 1 minuto. Não tire o cabo nem desligue o computador nesse tempo.",
        "About 1 minute. Do not unplug the cable or turn off the computer during this time.",
        "大约 1 分钟。这段时间请勿拔掉数据线，也不要关闭电脑。",
    ),
    (
        "Gravando… acompanhe a barra embaixo.",
        "Flashing… follow the bar at the bottom.",
        "正在刷写… 请查看下方的进度条。",
    ),
    (
        "Arquivo não encontrado: firmware\\projeto\\{file}",
        "File not found: firmware\\projeto\\{file}",
        "找不到文件：firmware\\projeto\\{file}",
    ),
    (
        "Testar e confirmar",
        "Test and confirm",
        "测试并确认",
    ),
    // --- Erros que chegam à tela (cópias, hooks, status line) ---
    ("nada para guardar", "nothing to save", "没有可保存的内容"),
    (
        "{name} mudou depois da cópia",
        "{name} changed after the backup",
        "{name} 在备份之后发生了变化",
    ),
    (
        "nenhum arquivo de cópia em {dir} (flash de 1 MB, firmware ou desenhos)",
        "no backup files in {dir} (1 MB flash, firmware or drawings)",
        "在 {dir} 中没有找到备份文件（1 MB 闪存、固件或图案）",
    ),
    (
        "sem pasta do usuário",
        "no user folder",
        "找不到用户文件夹",
    ),
    (
        "settings.json não é um objeto JSON",
        "settings.json is not a JSON object",
        "settings.json 不是 JSON 对象",
    ),
    (
        "\"hooks\" em settings.json não é um objeto",
        "\"hooks\" in settings.json is not an object",
        "settings.json 中的 \"hooks\" 不是对象",
    ),
    (
        "hooks.{event} não é uma lista",
        "hooks.{event} is not a list",
        "hooks.{event} 不是列表",
    ),
    (
        "{path} não é um JSON válido ({error}); nada foi alterado",
        "{path} is not valid JSON ({error}); nothing was changed",
        "{path} 不是有效的 JSON（{error}）；未做任何修改",
    ),
    ("Projeto v9", "Project v9", "项目 v9"),
    (
        "Igual à v8, mais a bateria: o app mostra a porcentagem e se está carregando.",
        "Same as v8, plus the battery: the app shows the percentage and whether it is charging.",
        "与 v8 相同，并增加电池信息：应用会显示电量百分比以及是否正在充电。",
    ),
];

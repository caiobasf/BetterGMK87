//! Traduções: worker.

pub const TABLE: &[(&str, &str, &str)] = &[
    // Nomes de operações que só aparecem em mensagens (os outros estão em app.rs).
    ("Leitura", "Reading", "读取"),
    ("Acerto da hora", "Setting the time", "校准时间"),
    // Mensagens de falha.
    (
        "{what} falhou: {erro}",
        "{what} failed: {erro}",
        "{what}失败：{erro}",
    ),
    ("{what}: {erro}", "{what}: {erro}", "{what}：{erro}"),
    (
        "{what}: precisa do firmware do projeto v7 conectado",
        "{what}: needs the project firmware v7 connected",
        "{what}：需要连接项目固件 v7",
    ),
    (
        "{what}: faça antes uma cópia de segurança com os desenhos do relógio",
        "{what}: first make a backup that includes the clock artwork",
        "{what}：请先做一份包含时钟图案的备份",
    ),
    (
        "esta versão do firmware do projeto só troca de tela",
        "this version of the project firmware can only switch screens",
        "此版本的项目固件只能切换屏幕",
    ),
    (
        "pedido sem suporte no firmware do projeto",
        "request not supported by the project firmware",
        "项目固件不支持此请求",
    ),
    (
        "a cópia precisa do firmware do projeto conectado",
        "the backup needs the project firmware connected",
        "备份需要连接项目固件",
    ),
    (
        "a área de dados da flash veio diferente nas duas leituras",
        "the flash data area differed between the two reads",
        "两次读取的闪存数据区内容不一致",
    ),
    (
        "gravar macros precisa do firmware do projeto v8",
        "writing macros needs the project firmware v8",
        "写入宏需要项目固件 v8",
    ),
    (
        "acertar a hora precisa do firmware do projeto v8 (ou do de fábrica, pelo cabo)",
        "setting the time needs the project firmware v8 (or the factory firmware, over the cable)",
        "校准时间需要项目固件 v8（或通过数据线使用出厂固件）",
    ),
    (
        "o estado dos bancos precisa do firmware do projeto v8",
        "the bank status needs the project firmware v8",
        "读取固件分区状态需要项目固件 v8",
    ),
    (
        "conecte o teclado com o firmware do projeto",
        "connect the keyboard running the project firmware",
        "请连接运行项目固件的键盘",
    ),
    (
        "gravar firmware só pelo cabo USB",
        "firmware can only be flashed over the USB cable",
        "只能通过 USB 数据线刷写固件",
    ),
    (
        "este firmware do projeto não se atualiza sozinho; instale a v8 pelo assistente (Configurações > Firmware)",
        "this project firmware cannot update itself; install v8 with the wizard (Settings > Firmware)",
        "此项目固件无法自行更新；请通过向导安装 v8（设置 > 固件）",
    ),
    (
        "faça antes uma cópia de segurança com o firmware de fábrica e a flash",
        "first make a backup that includes the factory firmware and the flash",
        "请先做一份包含出厂固件和闪存的备份",
    ),
    (
        "há uma versão em teste: confirme ou desligue o teclado antes",
        "a version is being tested: confirm it or turn the keyboard off first",
        "有一个版本正在测试：请先确认，或关闭键盘",
    ),
    (
        "o teclado diz rodar {rodando}, não {esperado}; nada foi gravado",
        "the keyboard says it is running {rodando}, not {esperado}; nothing was written",
        "键盘显示运行的是 {rodando}，而不是 {esperado}；未写入任何内容",
    ),
    (
        "ligue o teclado pelo cabo USB, com o firmware de fábrica",
        "connect the keyboard with the USB cable, running the factory firmware",
        "请用 USB 数据线连接键盘，并使用出厂固件",
    ),
    (
        "o V0111 apaga o firmware guardado no outro banco ao ligar; não é instalado por aqui",
        "the V0111 erases the firmware stored in the other bank at power-on; it is not installed from here",
        "V0111 在开机时会擦除另一个分区中保存的固件；不能在此安装",
    ),
    (
        "só grava a partir do V0105 de fábrica (o teclado mostra a revisão {revisao}); nada foi gravado",
        "it only flashes from the factory V0105 (the keyboard reports revision {revisao}); nothing was written",
        "只能从出厂 V0105 开始刷写（键盘显示的版本是 {revisao}）；未写入任何内容",
    ),
    (
        "o teclado roda {rodando}, não o V0105 conhecido; nada foi gravado",
        "the keyboard is running {rodando}, not the known V0105; nothing was written",
        "键盘运行的是 {rodando}，不是已知的 V0105；未写入任何内容",
    ),
    (
        "só pelo cabo, com o firmware do projeto",
        "only over the cable, with the project firmware",
        "只能通过数据线，并使用项目固件",
    ),
    // Status do Claude e troca de telas.
    (
        "{estado} ({now}) — integração desligada",
        "{estado} ({now}) — integration off",
        "{estado} ({now}) — 集成已关闭",
    ),
    (
        "{estado} ({now}) — tela não muda",
        "{estado} ({now}) — screen does not change",
        "{estado} ({now}) — 屏幕不切换",
    ),
    ("Teclado não conectado.", "Keyboard not connected.", "键盘未连接。"),
    (
        "Ainda não chegaram números da status line do Claude Code.",
        "No numbers from the Claude Code status line have arrived yet.",
        "尚未收到 Claude Code 状态栏的数据。",
    ),
    (
        "Envie as telas por este app uma vez antes: sem a cópia do último envio, as outras seriam apagadas.",
        "Send the screens from this app once first: without the copy of the last upload, the others would be erased.",
        "请先用本应用发送一次屏幕：没有上次发送的副本，其他屏幕会被清除。",
    ),
    (
        "Não há espaço para a tela de status: deixe 1 quadro livre na lista de telas e envie de novo.",
        "There is no room for the status screen: leave 1 frame free in the screen list and send again.",
        "状态屏幕没有空间：请在屏幕列表中留出 1 帧，然后重新发送。",
    ),
    (
        "Enviando status ({resumo}), {frames} quadros…",
        "Sending status ({resumo}), {frames} frames…",
        "正在发送状态（{resumo}），共 {frames} 帧…",
    ),
    (
        "{estado}: {tela}. Escolha outra tela na lista acima.",
        "{estado}: {tela}. Pick another screen in the list above.",
        "{estado}：{tela}。请在上方列表中选择其他屏幕。",
    ),
    (
        "{estado}: {tela} às {hora}",
        "{estado}: {tela} at {hora}",
        "{estado}：{tela}，{hora}",
    ),
    (
        "{estado}: troca para {tela} falhou ({erro})",
        "{estado}: switching to {tela} failed ({erro})",
        "{estado}：切换到 {tela} 失败（{erro}）",
    ),

];
